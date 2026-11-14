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

/// Extra chat-engine arguments for the vision projector. The projector follows the
/// model's device (`--device none` keeps it on the CPU too) and keeps the model's own
/// image token limits (`docs/decisions/2026-11-14-vision-projector.md`).
pub fn mmproj_args(mmproj_path: &Path) -> Vec<OsString> {
    vec!["--mmproj".into(), mmproj_path.as_os_str().to_owned()]
}

/// Which llama-server this is: the chat model, or the embedding model for hybrid search.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EngineKind {
    #[default]
    Chat,
    Embedding,
}

/// Embedding engine slots: one for a search query while another embeds documents.
pub const EMBED_SLOTS: u32 = 2;
/// Embedding engine CPU threads. Few, so it does not slow the chat model; a query is
/// a few dozen tokens.
pub const EMBED_THREADS: u32 = 2;

/// llama-server arguments for the embedding engine: same lockdown as the chat engine
/// (loopback, no web UI, offline, key in the environment), `--embedding`, a small
/// context per slot (`model.context_length` tokens), no prompt cache. Always on the
/// CPU (`--device none`): a query takes about 3 ms on two threads, while the GPU is
/// busy with the chat model (measured 11 ms there with the chat model running).
pub fn build_embedding_args(model: &ModelEntry, model_path: &Path, port: u16) -> Vec<OsString> {
    let per_slot = model.context_length.max(64);
    let total = per_slot * EMBED_SLOTS;
    let mut args: Vec<OsString> = vec![
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string().into(),
        "--model".into(),
        model_path.as_os_str().to_owned(),
        "--alias".into(),
        model.id.as_str().into(),
        "--embedding".into(),
        "--ctx-size".into(),
        total.to_string().into(),
        "--parallel".into(),
        EMBED_SLOTS.to_string().into(),
        "--batch-size".into(),
        total.to_string().into(),
        // An input must fit one physical batch.
        "--ubatch-size".into(),
        per_slot.to_string().into(),
        "--threads".into(),
        EMBED_THREADS.to_string().into(),
        "--threads-batch".into(),
        EMBED_THREADS.to_string().into(),
        "--no-ui".into(),
        "--offline".into(),
        "--cors-origins".into(),
        "localhost".into(),
        "--cache-ram".into(),
        "0".into(),
        "--log-colors".into(),
        "off".into(),
    ];
    args.extend(["--device".into(), "none".into()]);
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
    /// How long to wait for /health on each start. Usually [`health_timeout`].
    pub health_timeout: Duration,
    pub kind: EngineKind,
    /// Checked vision projector, passed as `--mmproj` (chat engine only).
    pub mmproj: Option<PathBuf>,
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

/// What to do after a start attempt fails or the engine crashes.
#[derive(Debug, PartialEq, Eq)]
pub enum NextStep {
    /// Try another engine build (an index into the plan).
    Fallback(usize),
    /// Try the same build again.
    Retry,
    GiveUp,
}

/// How a start attempt failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartFailure {
    /// The build cannot be run at all (missing file, no exec permission).
    Unrunnable,
    /// It exited before /health returned 200.
    Exited,
    /// No 200 from /health within the health timeout.
    Timeout,
}

/// One entry in the start plan: a build and whether it offloads to the GPU.
#[derive(Debug, Clone)]
pub struct Attempt {
    pub cand: Candidate,
    pub layers: GpuLayers,
}

impl Attempt {
    fn uses_gpu(&self) -> bool {
        self.layers == GpuLayers::Auto
    }
}

/// The builds to try, in order. When every build uses the GPU (macOS, which ships only
/// the Metal build), the last build is added again in CPU-only mode (`--device none`)
/// so a broken GPU path still ends on the CPU.
pub fn plan(candidates: &[Candidate], arch: &str) -> Vec<Attempt> {
    let mut out: Vec<Attempt> = candidates
        .iter()
        .map(|c| Attempt {
            cand: c.clone(),
            layers: gpu_layers_for(c.backend, arch),
        })
        .collect();
    if !out.is_empty() && out.iter().all(Attempt::uses_gpu) {
        let last = out[out.len() - 1].cand.clone();
        out.push(Attempt {
            cand: last,
            layers: GpuLayers::None,
        });
    }
    out
}

/// The first CPU-only entry after `idx`, else the next entry.
fn cpu_fallback(idx: usize, gpu: &[bool]) -> Option<usize> {
    (idx + 1..gpu.len())
        .find(|&i| !gpu[i])
        .or_else(|| (idx + 1 < gpu.len()).then_some(idx + 1))
}

/// Start failed on plan entry `idx` (`failures` so far on this entry; `gpu[i]` says
/// whether entry `i` uses the GPU).
///
/// - Unrunnable: move to the next entry at once.
/// - Timeout: a hang is not a port race, so do not retry the same build. A GPU build
///   goes straight to the first CPU entry; a CPU build goes to the next entry. The last
///   entry gets one retry.
/// - Exited: a busy port makes llama-server exit after it loads, so retry once with a
///   new port, then move on. The last entry keeps retrying until the restart budget is
///   spent.
pub fn after_start_failure(
    idx: usize,
    gpu: &[bool],
    failures: u32,
    kind: StartFailure,
) -> NextStep {
    let next = (idx + 1 < gpu.len()).then_some(idx + 1);
    match kind {
        StartFailure::Unrunnable => next.map_or(NextStep::GiveUp, NextStep::Fallback),
        StartFailure::Timeout => {
            let target = if gpu.get(idx).copied().unwrap_or(false) {
                cpu_fallback(idx, gpu)
            } else {
                next
            };
            match target {
                Some(n) => NextStep::Fallback(n),
                None if failures < 2 => NextStep::Retry,
                None => NextStep::GiveUp,
            }
        }
        StartFailure::Exited => {
            if failures < 2 {
                NextStep::Retry
            } else if let Some(n) = next {
                NextStep::Fallback(n)
            } else if failures <= MAX_RESTARTS {
                NextStep::Retry
            } else {
                NextStep::GiveUp
            }
        }
    }
}

/// The engine crashed after Ready on plan entry `idx` (`crashes` so far, counting this
/// one). Restart the same build up to [`MAX_RESTARTS`] times; after that a GPU build
/// falls back to the first CPU entry, and a CPU build gives up.
pub fn after_crash(idx: usize, gpu: &[bool], crashes: u32) -> NextStep {
    if crashes <= MAX_RESTARTS {
        return NextStep::Retry;
    }
    if gpu.get(idx).copied().unwrap_or(false)
        && let Some(n) = (idx + 1..gpu.len()).find(|&i| !gpu[i])
    {
        return NextStep::Fallback(n);
    }
    NextStep::GiveUp
}

fn loading(model: &ModelEntry, progress: Option<f32>, message: &str) -> EngineState {
    EngineState::Loading {
        model_id: model.id.clone(),
        progress,
        message: message.to_string(),
    }
}

pub(crate) fn log_line(log: &Option<SharedLog>, line: &str) {
    match log {
        Some(l) => append_line(l, line),
        None => tracing::debug!(target: "engine", "{line}"),
    }
}

/// Copy a child stream to the engine log line by line. Bytes that are not UTF-8 are
/// replaced, and reading never stops early, so the child never blocks on a full pipe.
pub(crate) fn pump(stream: impl AsyncRead + Unpin + Send + 'static, log: Option<SharedLog>) {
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

pub(crate) fn health_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .expect("reqwest client without TLS")
}

/// The arguments for one start of `job` on `port`.
fn job_args(job: &EngineJob, port: u16, layers: GpuLayers) -> Vec<OsString> {
    match job.kind {
        EngineKind::Chat => {
            let mut a = build_args(&job.model, &job.model_path, port, layers);
            if let Some(p) = &job.mmproj {
                a.extend(mmproj_args(p));
            }
            a
        }
        EngineKind::Embedding => build_embedding_args(&job.model, &job.model_path, port),
    }
}

/// The Ready state for `job` once its engine answers on `port`.
fn ready_state(job: &EngineJob, backend: EngineBackend, port: u16) -> EngineState {
    EngineState::Ready {
        model_id: job.model.id.clone(),
        backend,
        base_url: format!("http://127.0.0.1:{port}"),
        vision: job.kind == EngineKind::Chat && job.mmproj.is_some(),
    }
}

/// Spawn one build and wait until /health returns 200.
async fn start_once(
    attempt: &Attempt,
    job: &EngineJob,
    state: &watch::Sender<EngineState>,
    cancel: &CancellationToken,
) -> Result<Running, StartError> {
    let cand = &attempt.cand;
    let port = free_port().map_err(StartError::Spawn)?;
    let args = job_args(job, port, attempt.layers);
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
            "--- starting {} ({}{}) on port {port}",
            cand.exe.display(),
            cand.backend.slug(),
            if attempt.layers == GpuLayers::None && cand.backend.is_gpu() {
                ", CPU only"
            } else {
                ""
            }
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
    let timeout = job.health_timeout;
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
    let attempts = plan(&job.candidates, &job.arch);
    let gpu: Vec<bool> = attempts.iter().map(Attempt::uses_gpu).collect();
    let mut idx = 0usize;
    let mut failures = 0u32;
    let mut crashed = false;
    let mut fail_message = MSG_FAILED;
    while idx < attempts.len() {
        let attempt = &attempts[idx];
        let cand = &attempt.cand;
        state.send_replace(loading(
            &job.model,
            Some(0.0),
            if failures > 0 || crashed {
                MSG_RESTARTING
            } else {
                MSG_STARTING
            },
        ));
        let step = match start_once(attempt, &job, &state, &cancel).await {
            Ok(Running { mut child, port }) => {
                tracing::info!(backend = cand.backend.slug(), port, "engine ready");
                state.send_replace(ready_state(&job, cand.backend, port));
                tokio::select! {
                    status = child.wait() => {
                        crashed = true;
                        failures += 1;
                        let s = status.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string());
                        tracing::warn!("engine exited ({s}); crash {failures} of {MAX_RESTARTS}");
                        log_line(&job.engine_log, &format!("--- engine exited: {s}"));
                        fail_message = MSG_CRASHED;
                        after_crash(idx, &gpu, failures)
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
                let kind = match e {
                    StartError::Spawn(_) => StartFailure::Unrunnable,
                    StartError::Timeout => StartFailure::Timeout,
                    _ => StartFailure::Exited,
                };
                fail_message = MSG_FAILED;
                after_start_failure(idx, &gpu, failures, kind)
            }
        };
        match step {
            NextStep::Fallback(next) => {
                tracing::info!(
                    "falling back to {}{}",
                    attempts[next].cand.backend.slug(),
                    if attempts[next].uses_gpu() {
                        ""
                    } else {
                        " (CPU only)"
                    }
                );
                idx = next;
                failures = 0;
            }
            NextStep::Retry => {}
            NextStep::GiveUp => break,
        }
    }
    procguard::clear_pid(&job.pid_file);
    state.send_replace(EngineState::Failed {
        message: fail_message.into(),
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
    fn embedding_args_are_locked_down_and_small() {
        let model = ModelEntry {
            context_length: 512,
            ..crate::selection::tests::entry("bge", Tier::LibraryOnly)
        };
        let a = s(&build_embedding_args(&model, Path::new("/m/e.gguf"), 6000));
        let joined = a.join(" ");
        assert!(joined.starts_with("--host 127.0.0.1 --port 6000 --model /m/e.gguf --alias bge"));
        for part in [
            "--embedding",
            "--ctx-size 1024",
            "--parallel 2",
            "--ubatch-size 512",
            "--threads 2",
            "--no-ui",
            "--offline",
            "--cors-origins localhost",
            "--cache-ram 0",
        ] {
            assert!(joined.contains(part), "missing {part}");
        }
        for absent in ["--jinja", "--reasoning", "--temp", "--api-key"] {
            assert!(!joined.contains(absent), "unexpected {absent}");
        }
        assert_eq!(&a[a.len() - 2..], ["--device", "none"]);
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
        use StartFailure::*;
        // CUDA, Vulkan, CPU-AVX2, CPU-baseline.
        let gpu = [true, true, false, false];
        // First exit: retry the same build once (the port may have been taken).
        assert_eq!(after_start_failure(0, &gpu, 1, Exited), NextStep::Retry);
        // Second exit with builds left: move on to the next build.
        assert_eq!(
            after_start_failure(0, &gpu, 2, Exited),
            NextStep::Fallback(1)
        );
        // A build that cannot run at all falls back at once.
        assert_eq!(
            after_start_failure(0, &gpu, 1, Unrunnable),
            NextStep::Fallback(1)
        );
        // A GPU hang goes straight to the first CPU build, with no same-build retry.
        assert_eq!(
            after_start_failure(0, &gpu, 1, Timeout),
            NextStep::Fallback(2)
        );
        assert_eq!(
            after_start_failure(1, &gpu, 1, Timeout),
            NextStep::Fallback(2)
        );
        // A CPU hang moves to the next CPU build.
        assert_eq!(
            after_start_failure(2, &gpu, 1, Timeout),
            NextStep::Fallback(3)
        );
        // Last build: one retry after a hang, then give up.
        assert_eq!(after_start_failure(3, &gpu, 1, Timeout), NextStep::Retry);
        assert_eq!(after_start_failure(3, &gpu, 2, Timeout), NextStep::GiveUp);
        // Last build: retry exits until the budget is spent.
        assert_eq!(after_start_failure(3, &gpu, 2, Exited), NextStep::Retry);
        assert_eq!(
            after_start_failure(3, &gpu, MAX_RESTARTS, Exited),
            NextStep::Retry
        );
        assert_eq!(
            after_start_failure(3, &gpu, MAX_RESTARTS + 1, Exited),
            NextStep::GiveUp
        );
        assert_eq!(
            after_start_failure(3, &gpu, 1, Unrunnable),
            NextStep::GiveUp
        );
    }

    #[test]
    fn crash_policy() {
        let gpu = [true, true, false];
        for crashes in 1..=MAX_RESTARTS {
            assert_eq!(after_crash(0, &gpu, crashes), NextStep::Retry);
        }
        // Budget spent on a GPU build: the first CPU build, skipping other GPU builds.
        assert_eq!(
            after_crash(0, &gpu, MAX_RESTARTS + 1),
            NextStep::Fallback(2)
        );
        // Budget spent on the CPU build: give up.
        assert_eq!(after_crash(2, &gpu, MAX_RESTARTS + 1), NextStep::GiveUp);
        // A GPU build with no CPU build after it: give up.
        assert_eq!(after_crash(0, &[true], MAX_RESTARTS + 1), NextStep::GiveUp);
    }

    #[test]
    fn plan_adds_cpu_only_run_when_every_build_uses_the_gpu() {
        let c = |backend| Candidate {
            backend,
            exe: PathBuf::from("llama-server"),
        };
        // macOS on Apple silicon: Metal, then the same build with --device none.
        let p = plan(&[c(EngineBackend::Metal)], "aarch64");
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].layers, GpuLayers::Auto);
        assert_eq!(p[1].layers, GpuLayers::None);
        assert_eq!(p[1].cand.backend, EngineBackend::Metal);
        // Intel Mac: Metal is already CPU only.
        assert_eq!(plan(&[c(EngineBackend::Metal)], "x86_64").len(), 1);
        // A CPU build in the list: nothing added.
        let p = plan(
            &[c(EngineBackend::Vulkan), c(EngineBackend::CpuBaseline)],
            "x86_64",
        );
        assert_eq!(p.len(), 2);
        // Forced GPU build only: a CPU-only run of it is added.
        assert_eq!(plan(&[c(EngineBackend::Vulkan)], "x86_64").len(), 2);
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
            health_timeout: Duration::from_secs(30),
            kind: EngineKind::Chat,
            mmproj: None,
        }
    }

    /// A fake llama-server: appends one line to `<dir>/<name>.starts` on each start, then
    /// runs `body`. Uses python3 for /health; tests skip when it is missing.
    #[cfg(unix)]
    fn fake_engine(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join(name);
        let starts = dir.join(format!("{name}.starts"));
        std::fs::write(
            &script,
            format!("#!/bin/sh\necho x >> '{}'\n{body}\n", starts.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    #[cfg(unix)]
    fn starts(dir: &Path, name: &str) -> usize {
        std::fs::read_to_string(dir.join(format!("{name}.starts")))
            .map(|s| s.lines().count())
            .unwrap_or(0)
    }

    #[cfg(unix)]
    fn have_python() -> bool {
        std::process::Command::new("python3")
            .arg("-c")
            .arg("pass")
            .status()
            .is_ok_and(|s| s.success())
    }

    /// Serve 200 on /health at the `--port` argument. With `once`, exit 1 after the first
    /// request (a crash right after Ready).
    #[cfg(unix)]
    fn health_server(once: bool) -> String {
        let serve = if once {
            "s.handle_request(); sys.exit(1)"
        } else {
            "s.serve_forever()"
        };
        format!(
            "exec python3 -c \"import sys, http.server\nclass H(http.server.BaseHTTPRequestHandler):\n    def do_GET(self):\n        self.send_response(200); self.end_headers(); self.wfile.write(b'ok')\n    def log_message(self, *a): pass\np = int(sys.argv[sys.argv.index('--port') + 1])\ns = http.server.HTTPServer(('127.0.0.1', p), H)\n{serve}\n\" \"$@\""
        )
    }

    /// Wait until the engine is Ready on `backend`, or panic after `limit`.
    #[cfg(unix)]
    async fn wait_ready(
        rx: &mut watch::Receiver<EngineState>,
        backend: EngineBackend,
        limit: Duration,
    ) {
        tokio::time::timeout(limit, async {
            loop {
                if let EngineState::Ready { backend: b, .. } = &*rx.borrow_and_update()
                    && *b == backend
                {
                    return;
                }
                if rx.changed().await.is_err() {
                    panic!("supervisor ended: {:?}", *rx.borrow());
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("not ready on {backend:?}: {:?}", *rx.borrow()));
    }

    /// A job with a projector passes `--mmproj` and reports `vision: true`; without one,
    /// or on the embedding engine, neither. (Pure: no processes, so it cannot hold a
    /// forked file lock that `instance` tests would see.)
    #[test]
    fn projector_is_passed_and_reported() {
        let dir = Path::new("/d");
        let mut job = job_with(vec![], dir);
        let plain = s(&job_args(&job, 1, GpuLayers::None)).join(" ");
        assert!(!plain.contains("--mmproj"));
        assert!(matches!(
            ready_state(&job, EngineBackend::CpuAvx2, 1),
            EngineState::Ready { vision: false, .. }
        ));
        job.mmproj = Some(dir.join("p.gguf"));
        let with = s(&job_args(&job, 1, GpuLayers::None));
        let i = with.iter().position(|a| a == "--mmproj").unwrap();
        assert_eq!(with[i + 1], "/d/p.gguf");
        assert!(matches!(
            ready_state(&job, EngineBackend::CpuAvx2, 1),
            EngineState::Ready { vision: true, .. }
        ));
        job.kind = EngineKind::Embedding;
        assert!(
            !s(&job_args(&job, 1, GpuLayers::None))
                .join(" ")
                .contains("--mmproj")
        );
        assert!(matches!(
            ready_state(&job, EngineBackend::CpuAvx2, 1),
            EngineState::Ready { vision: false, .. }
        ));
    }

    /// A GPU build that hangs (never answers /health) is started once, then the CPU
    /// build runs. No second try of the hanging build.
    #[cfg(unix)]
    #[tokio::test]
    async fn gpu_hang_goes_to_cpu_without_retry() {
        if !have_python() {
            eprintln!("skipping: python3 not found");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let gpu = fake_engine(dir.path(), "gpu", "exec sleep 60");
        let cpu = fake_engine(dir.path(), "cpu", &health_server(false));
        let mut job = job_with(
            vec![
                (EngineBackend::Vulkan, gpu),
                (EngineBackend::CpuBaseline, cpu),
            ],
            dir.path(),
        );
        job.health_timeout = Duration::from_millis(800);
        let (tx, mut rx) = watch::channel(EngineState::NotStarted);
        let cancel = CancellationToken::new();
        let task = tokio::spawn(supervise(job, tx, cancel.clone()));
        wait_ready(&mut rx, EngineBackend::CpuBaseline, Duration::from_secs(20)).await;
        assert_eq!(starts(dir.path(), "gpu"), 1);
        assert_eq!(starts(dir.path(), "cpu"), 1);
        cancel.cancel();
        task.await.unwrap();
    }

    /// A GPU build that reaches Ready and then keeps crashing is restarted up to the
    /// budget, then the CPU build runs.
    #[cfg(unix)]
    #[tokio::test]
    async fn gpu_crashes_after_ready_fall_back_to_cpu() {
        if !have_python() {
            eprintln!("skipping: python3 not found");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let gpu = fake_engine(dir.path(), "gpu", &health_server(true));
        let cpu = fake_engine(dir.path(), "cpu", &health_server(false));
        let job = job_with(
            vec![
                (EngineBackend::Cuda, gpu),
                (EngineBackend::Vulkan, dir.path().join("missing")),
                (EngineBackend::CpuAvx2, cpu),
            ],
            dir.path(),
        );
        let (tx, mut rx) = watch::channel(EngineState::NotStarted);
        let cancel = CancellationToken::new();
        let task = tokio::spawn(supervise(job, tx, cancel.clone()));
        wait_ready(&mut rx, EngineBackend::CpuAvx2, Duration::from_secs(60)).await;
        assert_eq!(starts(dir.path(), "gpu") as u32, MAX_RESTARTS + 1);
        assert_eq!(starts(dir.path(), "cpu"), 1);
        cancel.cancel();
        task.await.unwrap();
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
