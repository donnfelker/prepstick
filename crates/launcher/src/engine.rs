//! Runs llama-server: argument construction, spawn, health polling, crash restarts,
//! and falling back to the next engine build when one will not start.

use std::ffi::OsString;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use prepstick_common::{EngineBackend, EngineState, ModelEntry, Tier};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::backend::Candidate;
use crate::logging::{SharedLog, append_line};
use crate::procguard;

/// Crash restarts allowed for one model before giving up.
pub const MAX_RESTARTS: u32 = 3;
const POLL_EVERY: Duration = Duration::from_millis(250);
/// Assumed read speed for the load-progress estimate (a decent USB 3 stick).
const ASSUMED_READ_BYTES_PER_SEC: u64 = 100 * 1024 * 1024;

pub const MSG_STARTING: &str = "Starting the model";
pub const MSG_LOADING: &str = "Loading the model";
pub const MSG_RESTARTING: &str = "The model stopped. Restarting it";
pub const MSG_FAILED: &str =
    "The model could not start. Details are in data/logs/engine.log. The library still works.";
pub const MSG_CRASHED: &str = "The model stopped working and could not be restarted. Details are in data/logs/engine.log. The library still works.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuLayers {
    /// llama-server's default (`--gpu-layers auto`, `--fit on`): offload what fits.
    Auto,
    /// CPU only (`--device none`). `docs/engine.md`: `--gpu-layers 0` alone is slower
    /// on Metal than `--device none`.
    None,
}

/// GPU builds offload. The macOS build also runs Intel Macs, whose engine has no Metal
/// library, so it runs CPU-only there. CPU builds have no GPU device either way.
pub fn gpu_layers_for(backend: EngineBackend, arch: &str) -> GpuLayers {
    match backend {
        EngineBackend::Metal if arch != "aarch64" => GpuLayers::None,
        b if b.is_gpu() => GpuLayers::Auto,
        _ => GpuLayers::None,
    }
}

/// Env var llama-server reads for its API key. Passed in the environment, not argv,
/// so it does not show in process listings.
pub const API_KEY_ENV: &str = "LLAMA_API_KEY";

/// Host-RAM prompt cache size. The default (up to 8 GiB) is too much on an 8 GB laptop.
pub fn cache_ram_mib(tier: Tier) -> u32 {
    match tier {
        Tier::Large => 2048,
        _ => 0,
    }
}

/// llama-server arguments, per `docs/engine.md` (llama.cpp b12110).
pub fn build_args(
    model: &ModelEntry,
    model_path: &Path,
    port: u16,
    layers: GpuLayers,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string().into(),
        "--model".into(),
        model_path.as_os_str().to_owned(),
        // Name the model in /v1/models after the manifest id.
        "--alias".into(),
        model.id.as_str().into(),
        // Always pass it: 0 would reserve the model's full training context.
        "--ctx-size".into(),
        model.context_length.to_string().into(),
        // One user, one slot.
        "--parallel".into(),
        "1".into(),
        "--jinja".into(),
        // Qwen3.5 thinks by default; that delays the first word by 12 to 60 s on a laptop.
        "--reasoning".into(),
        "off".into(),
        // The app has its own UI.
        "--no-ui".into(),
        // Never try to download anything.
        "--offline".into(),
        "--cors-origins".into(),
        "localhost".into(),
        "--cache-ram".into(),
        cache_ram_mib(model.tier).to_string().into(),
        "--log-colors".into(),
        "off".into(),
    ];
    // Qwen's suggested sampling for non-thinking mode. Requests can still override them.
    for (flag, value) in [
        ("--temp", "0.7"),
        ("--top-p", "0.8"),
        ("--top-k", "20"),
        ("--min-p", "0"),
        ("--presence-penalty", "1.5"),
    ] {
        args.push(flag.into());
        args.push(value.into());
    }
    if layers == GpuLayers::None {
        args.extend(["--device".into(), "none".into()]);
    }
    args
}

/// A free loopback port. The OS picks it; there is a small window before llama-server
/// binds it, and a lost race shows up as a failed start.
pub fn free_port() -> std::io::Result<u16> {
    let l = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
    Ok(l.local_addr()?.port())
}

/// Expected load time for a model file, for the progress estimate.
pub fn expected_load(size_bytes: u64) -> Duration {
    Duration::from_secs(3) + Duration::from_millis(size_bytes * 1000 / ASSUMED_READ_BYTES_PER_SEC)
}

/// How long to wait for /health before calling the start failed.
pub fn health_timeout(size_bytes: u64) -> Duration {
    Duration::from_secs(120) + expected_load(size_bytes) * 4
}

/// Progress estimate from elapsed time; never reaches 1.0 before the engine says ready.
pub fn estimate_progress(elapsed: Duration, expected: Duration) -> f32 {
    let p = elapsed.as_secs_f32() / expected.as_secs_f32().max(0.001);
    p.clamp(0.0, 0.95)
}

pub struct EngineJob {
    pub model: ModelEntry,
    pub model_path: PathBuf,
    pub candidates: Vec<Candidate>,
    pub arch: String,
    pub engine_log: Option<SharedLog>,
    pub pid_file: PathBuf,
    /// Sent as `LLAMA_API_KEY`. The app server sends it as `Authorization: Bearer`.
    pub api_key: Option<String>,
}

#[derive(Debug)]
enum StartError {
    Cancelled,
    Spawn(std::io::Error),
    Exited(String),
    Timeout,
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Cancelled => write!(f, "cancelled"),
            StartError::Spawn(e) => write!(f, "could not run it: {e}"),
            StartError::Exited(s) => write!(f, "it exited before it was ready ({s})"),
            StartError::Timeout => write!(f, "it was not ready in time"),
        }
    }
}

struct Running {
    child: Child,
    port: u16,
}

/// What to do after a start attempt fails.
#[derive(Debug, PartialEq, Eq)]
pub enum NextStep {
    /// Try the next engine build.
    Fallback(usize),
    /// Try the same build again.
    Retry,
    GiveUp,
}

/// Start failed on candidate `idx` (`failures` so far on this build). A busy port makes
/// llama-server exit after it loads, so a failed start is retried once with a new port.
/// After that, fall back to the next build; on the last build, keep retrying until the
/// restart budget is spent. A build that cannot be run at all (`retryable` false, e.g. a
/// missing file or no exec permission) falls back at once.
pub fn after_start_failure(
    idx: usize,
    n_candidates: usize,
    failures: u32,
    retryable: bool,
) -> NextStep {
    if retryable && failures < 2 {
        NextStep::Retry
    } else if idx + 1 < n_candidates {
        NextStep::Fallback(idx + 1)
    } else if retryable && failures <= MAX_RESTARTS {
        NextStep::Retry
    } else {
        NextStep::GiveUp
    }
}

fn loading(model: &ModelEntry, progress: Option<f32>, message: &str) -> EngineState {
    EngineState::Loading {
        model_id: model.id.clone(),
        progress,
        message: message.to_string(),
    }
}

fn log_line(log: &Option<SharedLog>, line: &str) {
    match log {
        Some(l) => append_line(l, line),
        None => tracing::debug!(target: "engine", "{line}"),
    }
}

/// Copy a child stream to the engine log line by line. Bytes that are not UTF-8 are
/// replaced, and reading never stops early, so the child never blocks on a full pipe.
fn pump(stream: impl AsyncRead + Unpin + Send + 'static, log: Option<SharedLog>) {
    tokio::spawn(async move {
        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buf);
                    log_line(&log, line.trim_end());
                }
            }
        }
    });
}

fn health_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .expect("reqwest client without TLS")
}

/// Spawn one build and wait until /health returns 200.
async fn start_once(
    cand: &Candidate,
    job: &EngineJob,
    state: &watch::Sender<EngineState>,
    cancel: &CancellationToken,
) -> Result<Running, StartError> {
    let port = free_port().map_err(StartError::Spawn)?;
    let args = build_args(
        &job.model,
        &job.model_path,
        port,
        gpu_layers_for(cand.backend, &job.arch),
    );
    let engine_dir = cand.exe.parent().unwrap_or(Path::new("."));
    let mut cmd = Command::new(&cand.exe);
    cmd.args(&args)
        .current_dir(engine_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // Settings from the user's environment must not change how the engine runs.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("LLAMA_ARG_") {
            cmd.env_remove(key);
        }
    }
    match &job.api_key {
        Some(key) => cmd.env(API_KEY_ENV, key),
        None => cmd.env_remove(API_KEY_ENV),
    };
    if cfg!(target_os = "linux") {
        // llama.cpp Linux builds keep their .so files beside the binary.
        let mut lib_path = OsString::from(engine_dir.as_os_str());
        if let Some(old) = std::env::var_os("LD_LIBRARY_PATH") {
            lib_path.push(":");
            lib_path.push(old);
        }
        cmd.env("LD_LIBRARY_PATH", lib_path);
    }
    procguard::prepare(&mut cmd);

    log_line(
        &job.engine_log,
        &format!(
            "--- starting {} ({}) on port {port}",
            cand.exe.display(),
            cand.backend.slug()
        ),
    );
    tracing::info!(
        backend = cand.backend.slug(),
        port,
        "starting engine {}",
        cand.exe.display()
    );
    let mut child = cmd.spawn().map_err(StartError::Spawn)?;
    procguard::adopt(&child);
    if let Some(pid) = child.id() {
        procguard::write_pid(&job.pid_file, pid);
    }
    if let Some(out) = child.stdout.take() {
        pump(out, job.engine_log.clone());
    }
    if let Some(err) = child.stderr.take() {
        pump(err, job.engine_log.clone());
    }

    let client = health_client();
    let url = format!("http://127.0.0.1:{port}/health");
    let started = Instant::now();
    let expected = expected_load(job.model.size_bytes);
    let timeout = health_timeout(job.model.size_bytes);
    let mut message = MSG_STARTING;
    loop {
        tokio::select! {
            status = child.wait() => {
                let s = status.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string());
                return Err(StartError::Exited(s));
            }
            _ = cancel.cancelled() => {
                stop_child(&mut child).await;
                return Err(StartError::Cancelled);
            }
            _ = tokio::time::sleep(POLL_EVERY) => {}
        }
        match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => return Ok(Running { child, port }),
            // 503 while the model loads.
            Ok(_) => message = MSG_LOADING,
            // Not listening yet.
            Err(_) => {}
        }
        let elapsed = started.elapsed();
        if elapsed > timeout {
            stop_child(&mut child).await;
            return Err(StartError::Timeout);
        }
        state.send_replace(loading(
            &job.model,
            Some(estimate_progress(elapsed, expected)),
            message,
        ));
    }
}

async fn stop_child(child: &mut Child) {
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
}

/// Run the engine for one model until `cancel` fires. Publishes Loading, Ready, and
/// Failed on `state`. Returns when cancelled or after giving up.
pub async fn supervise(
    job: EngineJob,
    state: watch::Sender<EngineState>,
    cancel: CancellationToken,
) {
    let mut idx = 0usize;
    let mut failures = 0u32;
    while idx < job.candidates.len() {
        let cand = &job.candidates[idx];
        state.send_replace(loading(
            &job.model,
            Some(0.0),
            if failures > 0 {
                MSG_RESTARTING
            } else {
                MSG_STARTING
            },
        ));
        match start_once(cand, &job, &state, &cancel).await {
            Ok(Running { mut child, port }) => {
                tracing::info!(backend = cand.backend.slug(), port, "engine ready");
                state.send_replace(EngineState::Ready {
                    model_id: job.model.id.clone(),
                    backend: cand.backend,
                    base_url: format!("http://127.0.0.1:{port}"),
                });
                tokio::select! {
                    status = child.wait() => {
                        failures += 1;
                        let s = status.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string());
                        tracing::warn!("engine exited ({s}); crash {failures} of {MAX_RESTARTS}");
                        log_line(&job.engine_log, &format!("--- engine exited: {s}"));
                        if failures > MAX_RESTARTS {
                            procguard::clear_pid(&job.pid_file);
                            state.send_replace(EngineState::Failed { message: MSG_CRASHED.into() });
                            return;
                        }
                        // Restart the same build.
                    }
                    _ = cancel.cancelled() => {
                        stop_child(&mut child).await;
                        procguard::clear_pid(&job.pid_file);
                        return;
                    }
                }
            }
            Err(StartError::Cancelled) => {
                procguard::clear_pid(&job.pid_file);
                return;
            }
            Err(e) => {
                failures += 1;
                tracing::warn!(backend = cand.backend.slug(), "engine did not start: {e}");
                log_line(&job.engine_log, &format!("--- engine did not start: {e}"));
                let retryable = !matches!(e, StartError::Spawn(_));
                match after_start_failure(idx, job.candidates.len(), failures, retryable) {
                    NextStep::Fallback(next) => {
                        tracing::info!("falling back to {}", job.candidates[next].backend.slug());
                        idx = next;
                        failures = 0;
                    }
                    NextStep::Retry => {}
                    NextStep::GiveUp => break,
                }
            }
        }
    }
    procguard::clear_pid(&job.pid_file);
    state.send_replace(EngineState::Failed {
        message: MSG_FAILED.into(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn args_match_engine_doc() {
        let model = ModelEntry {
            context_length: 16384,
            ..crate::selection::tests::entry("qwen", Tier::Standard)
        };
        let gpu = s(&build_args(
            &model,
            Path::new("/m/q.gguf"),
            5000,
            GpuLayers::Auto,
        ));
        let joined = gpu.join(" ");
        assert!(joined.starts_with("--host 127.0.0.1 --port 5000 --model /m/q.gguf --alias qwen"));
        for part in [
            "--ctx-size 16384",
            "--parallel 1",
            "--jinja",
            "--reasoning off",
            "--no-ui",
            "--offline",
            "--cors-origins localhost",
            "--cache-ram 0",
            "--log-colors off",
            "--temp 0.7 --top-p 0.8 --top-k 20 --min-p 0 --presence-penalty 1.5",
        ] {
            assert!(joined.contains(part), "missing {part}");
        }
        assert!(!joined.contains("--device"));
        assert!(
            !joined.contains("--api-key"),
            "the key goes in the environment"
        );

        let cpu = s(&build_args(
            &model,
            Path::new("/m/q.gguf"),
            5000,
            GpuLayers::None,
        ));
        assert_eq!(&cpu[cpu.len() - 2..], ["--device", "none"]);

        let large = ModelEntry {
            tier: Tier::Large,
            ..model
        };
        let l = s(&build_args(&large, Path::new("/m"), 1, GpuLayers::Auto)).join(" ");
        assert!(l.contains("--cache-ram 2048"));
    }

    #[test]
    fn layers_per_backend() {
        assert_eq!(
            gpu_layers_for(EngineBackend::Metal, "aarch64"),
            GpuLayers::Auto
        );
        assert_eq!(
            gpu_layers_for(EngineBackend::Metal, "x86_64"),
            GpuLayers::None
        );
        assert_eq!(
            gpu_layers_for(EngineBackend::Vulkan, "x86_64"),
            GpuLayers::Auto
        );
        assert_eq!(
            gpu_layers_for(EngineBackend::CpuAvx2, "x86_64"),
            GpuLayers::None
        );
    }

    #[test]
    fn fallback_policy() {
        // First failure: retry the same build once (the port may have been taken).
        assert_eq!(after_start_failure(0, 3, 1, true), NextStep::Retry);
        // Second failure of a GPU build with CPU builds left: move on.
        assert_eq!(after_start_failure(0, 3, 2, true), NextStep::Fallback(1));
        // A build that cannot run at all falls back at once.
        assert_eq!(after_start_failure(0, 3, 1, false), NextStep::Fallback(1));
        // Last build: retry until the budget is spent.
        assert_eq!(after_start_failure(2, 3, 2, true), NextStep::Retry);
        assert_eq!(
            after_start_failure(2, 3, MAX_RESTARTS, true),
            NextStep::Retry
        );
        assert_eq!(
            after_start_failure(2, 3, MAX_RESTARTS + 1, true),
            NextStep::GiveUp
        );
        assert_eq!(after_start_failure(2, 3, 1, false), NextStep::GiveUp);
    }

    #[test]
    fn progress_estimate() {
        let exp = expected_load(1000 * 1024 * 1024);
        assert!(exp > Duration::from_secs(10));
        assert_eq!(estimate_progress(Duration::ZERO, exp), 0.0);
        assert_eq!(estimate_progress(exp * 10, exp), 0.95);
        assert!(health_timeout(0) >= Duration::from_secs(120));
    }

    #[test]
    fn free_port_is_loopback_and_nonzero() {
        assert_ne!(free_port().unwrap(), 0);
    }

    fn job_with(exes: Vec<(EngineBackend, PathBuf)>, dir: &Path) -> EngineJob {
        EngineJob {
            model: crate::selection::tests::entry("m", prepstick_common::Tier::Standard),
            model_path: dir.join("m.gguf"),
            candidates: exes
                .into_iter()
                .map(|(backend, exe)| Candidate { backend, exe })
                .collect(),
            arch: "x86_64".into(),
            engine_log: None,
            pid_file: dir.join("engine.pid"),
            api_key: None,
        }
    }

    /// Builds that exit at once are tried in order, retried, and end in Failed.
    #[cfg(unix)]
    #[tokio::test]
    async fn failing_builds_fall_back_then_fail() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("llama-server");
        std::fs::write(&script, "#!/bin/sh\nexit 3\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let job = job_with(
            vec![
                (EngineBackend::Vulkan, script.clone()),
                (EngineBackend::CpuBaseline, script),
            ],
            dir.path(),
        );
        let (tx, rx) = watch::channel(EngineState::NotStarted);
        supervise(job, tx, CancellationToken::new()).await;
        assert!(matches!(*rx.borrow(), EngineState::Failed { .. }));
    }

    /// A missing binary is a spawn error, which also falls through to Failed.
    #[tokio::test]
    async fn missing_binary_fails() {
        let dir = tempfile::tempdir().unwrap();
        let job = job_with(
            vec![(EngineBackend::CpuBaseline, dir.path().join("nope"))],
            dir.path(),
        );
        let (tx, rx) = watch::channel(EngineState::NotStarted);
        supervise(job, tx, CancellationToken::new()).await;
        assert!(matches!(*rx.borrow(), EngineState::Failed { .. }));
    }
}
