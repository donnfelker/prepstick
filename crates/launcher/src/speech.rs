//! The speech engine for voice input: whisper.cpp `whisper-server`, on loopback only,
//! started on first use and stopped after a while without use.
//! See `docs/decisions/2026-11-14-speech-sidecar-lockdown.md` and
//! `docs/decisions/2026-11-14-speech-on-demand.md`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prepstick_common::SpeechEntry;
use prepstick_common::speech::{BoxFuture, SpeechError, SpeechService, SpeechState};
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

use crate::engine::{free_port, health_client, log_line, pump};
use crate::integrity::{self, Verdict};
use crate::logging::SharedLog;
use crate::procguard;

/// Stop the engine after this long without a request. Starting again takes about a
/// second (the model is 148 MB), and the engine holds about 0.3 GB while it runs.
pub const IDLE_STOP: Duration = Duration::from_secs(5 * 60);
/// How long to wait for /health after a start.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(60);
/// One transcription, at most (2 minutes of audio is about 4 s on a slow CPU).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// PID file of the speech engine, beside `engine.pid`.
pub const PID_FILE: &str = "speech-engine.pid";

pub const MSG_NO_MODEL: &str = "The speech model (models/ggml-base.en.bin) is missing or damaged, so voice input is off. Typing still works.";
pub const MSG_NO_START: &str = "The speech engine could not start. Details are in data/logs/speech-engine.log. Typing still works.";
pub const MSG_STOPPED: &str = "The speech engine stopped while listening. Try again.";
pub const MSG_BAD_ANSWER: &str =
    "The speech engine gave an answer Prep Stick could not read. Try again.";
const POLL_EVERY: Duration = Duration::from_millis(100);

/// Threads for speech. Whisper base.en needs few; the chat model is idle while the user
/// talks, but the browser and the rest of the computer are not.
pub const MAX_SPEECH_THREADS: usize = 4;

/// How the speech engine runs on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechDevice {
    /// Metal on Apple Silicon (the macOS build is universal; Intel Macs use the CPU).
    Gpu,
    Cpu,
}

/// GPU only for the Apple Silicon slice of the macOS build. The Windows and Linux builds
/// are CPU builds (`scripts/fetch-speech.sh`).
pub fn device_for(os: &str, arch: &str) -> SpeechDevice {
    if os == "macos" && arch == "aarch64" {
        SpeechDevice::Gpu
    } else {
        SpeechDevice::Cpu
    }
}

pub fn threads_for(available: usize) -> usize {
    available.clamp(1, MAX_SPEECH_THREADS)
}

/// A random URL prefix for every whisper-server route. whisper-server has no API key and
/// answers any origin (`Access-Control-Allow-Origin: *`), so without the prefix any web
/// page in the browser could reach it on its loopback port. 128 random bits, as hex.
pub fn request_secret() -> String {
    let mut bytes = [0u8; 16];
    rand::fill(&mut bytes);
    format!("/{}", hex::encode(bytes))
}

/// whisper-server arguments (whisper.cpp b5454). Loopback only, routes under `secret`,
/// no static files, no ffmpeg (`--convert` runs a shell command; the app server converts
/// audio itself), English, no timestamps, non-speech tokens suppressed.
pub fn build_speech_args(
    model_path: &Path,
    port: u16,
    secret: &str,
    language: &str,
    device: SpeechDevice,
    threads: usize,
    engine_dir: &Path,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string().into(),
        "--model".into(),
        model_path.as_os_str().to_owned(),
        "--request-path".into(),
        secret.into(),
        // The default serves files from examples/server/public under the current folder.
        // A folder that does not exist turns static files off.
        "--public".into(),
        engine_dir.join("no-static-files").into_os_string(),
        "--language".into(),
        language.into(),
        "--threads".into(),
        threads.to_string().into(),
        "--no-timestamps".into(),
        "--suppress-nst".into(),
    ];
    if device == SpeechDevice::Cpu {
        args.push("--no-gpu".into());
    }
    args
}

/// Everything the speech manager needs.
pub struct SpeechConfig {
    pub entry: SpeechEntry,
    pub model_path: PathBuf,
    /// Builds in search order (`StickPaths::speech_candidates`); the first runnable wins.
    pub candidates: Vec<PathBuf>,
    /// Hash cache shared with the model checks (`data/verified.json`).
    pub hash_cache: PathBuf,
    pub pid_file: PathBuf,
    pub log: Option<SharedLog>,
    pub device: SpeechDevice,
    pub threads: usize,
    pub idle: Duration,
    pub health_timeout: Duration,
    pub request_timeout: Duration,
}

impl SpeechConfig {
    /// `None` when this stick has no speech model or no speech engine for this computer:
    /// voice input is then not offered at all.
    pub fn available(
        entry: Option<&SpeechEntry>,
        paths: &prepstick_common::StickPaths,
        exe_dir: Option<&Path>,
    ) -> Option<(SpeechEntry, PathBuf, Vec<PathBuf>)> {
        let entry = entry?.clone();
        let model = paths.model_file(&entry.file);
        let candidates: Vec<PathBuf> = paths
            .speech_candidates(exe_dir)
            .into_iter()
            .filter(|p| p.is_file())
            .collect();
        if !model.is_file() || candidates.is_empty() {
            return None;
        }
        Some((entry, model, candidates))
    }
}

struct Running {
    child: Child,
    /// `http://127.0.0.1:<port>/<secret>`.
    base: String,
}

struct Inner {
    running: Option<Running>,
    last_used: Instant,
    /// The model passed its SHA-256 check this session.
    verified: bool,
}

/// Starts whisper-server on the first transcription, serves one transcription at a time,
/// and stops it after `idle` without use. Implements [`SpeechService`] for the app server.
pub struct SpeechManager {
    cfg: SpeechConfig,
    inner: tokio::sync::Mutex<Inner>,
    state: Mutex<SpeechState>,
    http: reqwest::Client,
    shutdown: CancellationToken,
}

impl SpeechManager {
    pub fn new(cfg: SpeechConfig) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(cfg.request_timeout)
            .build()
            .expect("reqwest client without TLS");
        Arc::new(Self {
            cfg,
            inner: tokio::sync::Mutex::new(Inner {
                running: None,
                last_used: Instant::now(),
                verified: false,
            }),
            state: Mutex::new(SpeechState::Stopped),
            http,
            shutdown: CancellationToken::new(),
        })
    }

    fn set_state(&self, s: SpeechState) {
        if let Ok(mut g) = self.state.lock() {
            *g = s;
        }
    }

    /// Whether the engine process is running now.
    #[cfg(test)]
    pub async fn is_running(&self) -> bool {
        self.inner.lock().await.running.is_some()
    }

    /// Check the model file once per session (hash cached across sessions).
    async fn verify_model(&self) -> Result<(), SpeechError> {
        let path = self.cfg.model_path.clone();
        let cache = self.cfg.hash_cache.clone();
        let (sha, size) = (self.cfg.entry.sha256.clone(), self.cfg.entry.size_bytes);
        let verdict = tokio::task::spawn_blocking(move || {
            integrity::verify(&path, &sha, size, &cache, &AtomicBool::new(false), |_| {})
        })
        .await
        .map_err(|e| SpeechError::Unavailable(format!("{MSG_NO_MODEL} ({e})")))?;
        match verdict {
            Ok(Verdict::Ok { hashed }) => {
                tracing::info!(hashed, "speech model verified");
                Ok(())
            }
            other => {
                tracing::warn!(
                    "speech model {} failed its check ({other:?})",
                    self.cfg.model_path.display()
                );
                Err(SpeechError::Unavailable(MSG_NO_MODEL.into()))
            }
        }
    }

    /// Spawn one build on one device and wait for /health.
    async fn spawn_once(&self, exe: &Path, device: SpeechDevice) -> Result<Running, String> {
        let port = free_port().map_err(|e| e.to_string())?;
        let secret = request_secret();
        let dir = exe.parent().unwrap_or(Path::new("."));
        let args = build_speech_args(
            &self.cfg.model_path,
            port,
            &secret,
            &self.cfg.entry.language,
            device,
            self.cfg.threads,
            dir,
        );
        let mut cmd = Command::new(exe);
        cmd.args(&args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if cfg!(target_os = "linux") {
            // The Linux build keeps its .so files beside the binary.
            let mut lib_path = OsString::from(dir.as_os_str());
            if let Some(old) = std::env::var_os("LD_LIBRARY_PATH") {
                lib_path.push(":");
                lib_path.push(old);
            }
            cmd.env("LD_LIBRARY_PATH", lib_path);
        }
        procguard::prepare(&mut cmd);
        log_line(
            &self.cfg.log,
            &format!(
                "--- starting {} ({}) on port {port}",
                exe.display(),
                if device == SpeechDevice::Gpu {
                    "GPU"
                } else {
                    "CPU"
                }
            ),
        );
        let mut child = cmd.spawn().map_err(|e| format!("could not run it: {e}"))?;
        procguard::adopt(&child);
        if let Some(pid) = child.id() {
            procguard::write_pid(&self.cfg.pid_file, pid);
        }
        if let Some(out) = child.stdout.take() {
            pump(out, self.cfg.log.clone());
        }
        if let Some(err) = child.stderr.take() {
            pump(err, self.cfg.log.clone());
        }
        let base = format!("http://127.0.0.1:{port}{secret}");
        let health = format!("{base}/health");
        let client = health_client();
        let started = Instant::now();
        loop {
            tokio::select! {
                status = child.wait() => {
                    let s = status.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string());
                    return Err(format!("it exited before it was ready ({s})"));
                }
                _ = self.shutdown.cancelled() => {
                    stop_child(&mut child).await;
                    return Err("shutting down".into());
                }
                _ = tokio::time::sleep(POLL_EVERY) => {}
            }
            if let Ok(r) = client.get(&health).send().await
                && r.status().is_success()
            {
                tracing::info!(port, ?device, "speech engine ready");
                return Ok(Running { child, base });
            }
            if started.elapsed() > self.cfg.health_timeout {
                stop_child(&mut child).await;
                return Err("it was not ready in time".into());
            }
        }
    }

    /// Start the engine: first runnable build, on the GPU when there is one, then on the
    /// CPU if the GPU start fails.
    async fn start(&self, inner: &mut Inner) -> Result<(), SpeechError> {
        self.set_state(SpeechState::Starting);
        if !inner.verified {
            if let Err(e) = self.verify_model().await {
                self.set_state(SpeechState::Failed {
                    message: e.to_string(),
                });
                return Err(e);
            }
            inner.verified = true;
        }
        let Some(exe) = self
            .cfg
            .candidates
            .iter()
            .find(|p| crate::backend::is_runnable(p))
            .cloned()
        else {
            tracing::error!("no runnable speech engine in {:?}", self.cfg.candidates);
            self.set_state(SpeechState::Failed {
                message: MSG_NO_START.into(),
            });
            return Err(SpeechError::Unavailable(MSG_NO_START.into()));
        };
        let mut devices = vec![self.cfg.device];
        if self.cfg.device == SpeechDevice::Gpu {
            devices.push(SpeechDevice::Cpu);
        }
        for device in devices {
            if self.shutdown.is_cancelled() {
                return Err(SpeechError::ShuttingDown);
            }
            match self.spawn_once(&exe, device).await {
                Ok(r) => {
                    inner.running = Some(r);
                    self.set_state(SpeechState::Ready);
                    return Ok(());
                }
                Err(e) => {
                    tracing::warn!(?device, "speech engine did not start: {e}");
                    log_line(&self.cfg.log, &format!("--- did not start: {e}"));
                }
            }
        }
        procguard::clear_pid(&self.cfg.pid_file);
        self.set_state(SpeechState::Failed {
            message: MSG_NO_START.into(),
        });
        Err(SpeechError::Unavailable(MSG_NO_START.into()))
    }

    async fn post(&self, base: &str, wav: Vec<u8>) -> Result<String, SpeechError> {
        let (body, content_type) = multipart_wav(wav);
        let resp = self
            .http
            .post(format!("{base}/inference"))
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(body)
            .send()
            .await
            .map_err(|e| {
                tracing::warn!("speech request failed: {e}");
                SpeechError::Failed(MSG_STOPPED.into())
            })?;
        let status = resp.status();
        let json: serde_json::Value = resp.json().await.map_err(|e| {
            tracing::warn!("speech answer not JSON ({status}): {e}");
            SpeechError::Failed(MSG_BAD_ANSWER.into())
        })?;
        match json.get("text").and_then(|t| t.as_str()) {
            Some(t) if status.is_success() => Ok(t.to_string()),
            _ => {
                tracing::warn!(
                    "speech engine error ({status}): {}",
                    json.get("error").and_then(|e| e.as_str()).unwrap_or("?")
                );
                Err(SpeechError::Failed(MSG_BAD_ANSWER.into()))
            }
        }
    }

    async fn transcribe_wav(&self, wav: Vec<u8>) -> Result<String, SpeechError> {
        let mut inner = self.inner.lock().await;
        if self.shutdown.is_cancelled() {
            return Err(SpeechError::ShuttingDown);
        }
        if let Some(r) = inner.running.as_mut()
            && let Ok(Some(status)) = r.child.try_wait()
        {
            tracing::warn!("speech engine had exited ({status}); starting it again");
            log_line(&self.cfg.log, &format!("--- engine exited: {status}"));
            inner.running = None;
        }
        if inner.running.is_none() {
            self.start(&mut inner).await?;
        }
        let base = inner
            .running
            .as_ref()
            .map(|r| r.base.clone())
            .unwrap_or_default();
        let result = tokio::select! {
            r = self.post(&base, wav) => r,
            _ = self.shutdown.cancelled() => Err(SpeechError::ShuttingDown),
        };
        inner.last_used = Instant::now();
        if result.is_err()
            && let Some(r) = inner.running.as_mut()
            && !matches!(r.child.try_wait(), Ok(None))
        {
            inner.running = None;
            procguard::clear_pid(&self.cfg.pid_file);
            self.set_state(SpeechState::Stopped);
        }
        result
    }

    /// Stop the engine if it has not been used for `idle`. Skips when a transcription
    /// holds the engine.
    pub async fn stop_if_idle(&self) -> bool {
        let Ok(mut inner) = self.inner.try_lock() else {
            return false;
        };
        if inner.running.is_none() || inner.last_used.elapsed() < self.cfg.idle {
            return false;
        }
        if let Some(mut r) = inner.running.take() {
            stop_child(&mut r.child).await;
        }
        procguard::clear_pid(&self.cfg.pid_file);
        self.set_state(SpeechState::Stopped);
        tracing::info!(
            "speech engine stopped after {} s without use",
            self.cfg.idle.as_secs()
        );
        log_line(&self.cfg.log, "--- stopped (not used for a while)");
        true
    }

    /// Check for idle every few seconds until shutdown.
    pub async fn run_idle_watch(self: Arc<Self>) {
        let tick = (self.cfg.idle / 4).clamp(Duration::from_millis(50), Duration::from_secs(15));
        let mut interval = tokio::time::interval(tick);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = interval.tick() => { self.stop_if_idle().await; }
                _ = self.shutdown.cancelled() => return,
            }
        }
    }

    /// Stop the engine for good (launcher shutdown).
    pub async fn shutdown(&self) {
        self.shutdown.cancel();
        let mut inner = self.inner.lock().await;
        if let Some(mut r) = inner.running.take() {
            stop_child(&mut r.child).await;
        }
        procguard::clear_pid(&self.cfg.pid_file);
        self.set_state(SpeechState::Stopped);
    }
}

impl SpeechService for SpeechManager {
    fn state(&self) -> SpeechState {
        self.state
            .lock()
            .map(|s| s.clone())
            .unwrap_or(SpeechState::Stopped)
    }

    fn transcribe(&self, wav: Vec<u8>) -> BoxFuture<'_, Result<String, SpeechError>> {
        Box::pin(self.transcribe_wav(wav))
    }
}

async fn stop_child(child: &mut Child) {
    let _ = child.start_kill();
    let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
}

/// The `/inference` form: the WAV as `file`, temperature 0, JSON answer. Built by hand so
/// reqwest needs no multipart feature.
pub fn multipart_wav(wav: Vec<u8>) -> (Vec<u8>, String) {
    let mut b = [0u8; 12];
    rand::fill(&mut b);
    let boundary = format!("prepstick{}", hex::encode(b));
    let mut body = Vec::with_capacity(wav.len() + 512);
    for (name, value) in [("temperature", "0.0"), ("response_format", "json")] {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(&wav);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (body, format!("multipart/form-data; boundary={boundary}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_are_locked_down() {
        let a = build_speech_args(
            Path::new("/stick/models/ggml-base.en.bin"),
            4321,
            "/abc",
            "en",
            SpeechDevice::Cpu,
            4,
            Path::new("/stick/bin/x/engine-speech"),
        );
        let s: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
        let after = |flag: &str| s[s.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(after("--host"), "127.0.0.1");
        assert_eq!(after("--port"), "4321");
        assert_eq!(after("--request-path"), "/abc");
        assert_eq!(after("--language"), "en");
        assert!(after("--public").ends_with("no-static-files"));
        assert!(s.contains(&"--no-gpu".to_string()));
        assert!(!s.iter().any(|x| x == "--convert" || x == "--tmp-dir"));
        let gpu = build_speech_args(
            Path::new("m"),
            1,
            "/s",
            "en",
            SpeechDevice::Gpu,
            2,
            Path::new("."),
        );
        assert!(!gpu.iter().any(|x| x == "--no-gpu"));
    }

    #[test]
    fn secret_is_random_hex_path() {
        let a = request_secret();
        assert_eq!(a.len(), 33);
        assert!(a.starts_with('/'));
        assert!(a[1..].chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, request_secret());
    }

    fn config(dir: &Path, model: PathBuf, candidates: Vec<PathBuf>) -> SpeechConfig {
        SpeechConfig {
            entry: SpeechEntry {
                id: "whisper-base.en".into(),
                file: "ggml-base.en.bin".into(),
                sha256: "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002".into(),
                size_bytes: 147_964_211,
                license: "MIT".into(),
                language: "en".into(),
            },
            model_path: model,
            candidates,
            hash_cache: dir.join(integrity::CACHE_FILE),
            pid_file: dir.join(PID_FILE),
            log: None,
            device: device_for(std::env::consts::OS, std::env::consts::ARCH),
            threads: 4,
            idle: Duration::from_millis(500),
            health_timeout: HEALTH_TIMEOUT,
            request_timeout: REQUEST_TIMEOUT,
        }
    }

    #[test]
    fn offered_only_with_model_and_engine() {
        let dir = tempfile::tempdir().unwrap();
        let paths = prepstick_common::StickPaths::new(dir.path());
        let entry = config(dir.path(), PathBuf::new(), vec![]).entry;
        assert!(SpeechConfig::available(None, &paths, None).is_none());
        assert!(SpeechConfig::available(Some(&entry), &paths, None).is_none());
        std::fs::create_dir_all(paths.models()).unwrap();
        std::fs::write(paths.model_file(&entry.file), b"x").unwrap();
        assert!(SpeechConfig::available(Some(&entry), &paths, None).is_none());
        let exe = paths.speech_candidates(None)[0].clone();
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::write(&exe, b"x").unwrap();
        let (_, model, candidates) = SpeechConfig::available(Some(&entry), &paths, None).unwrap();
        assert_eq!(model, paths.model_file(&entry.file));
        assert_eq!(candidates, vec![exe]);
    }

    #[tokio::test]
    async fn damaged_model_is_reported_and_nothing_starts() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("ggml-base.en.bin");
        std::fs::write(&model, b"not a model").unwrap();
        let m = SpeechManager::new(config(dir.path(), model, vec![dir.path().join("nope")]));
        let err = m.transcribe(b"RIFF".to_vec()).await.unwrap_err();
        assert_eq!(err, SpeechError::Unavailable(MSG_NO_MODEL.into()));
        assert!(matches!(m.state(), SpeechState::Failed { .. }));
        assert!(!m.is_running().await);
        m.shutdown().await;
        assert_eq!(
            m.transcribe(vec![]).await.unwrap_err(),
            SpeechError::ShuttingDown
        );
    }

    #[test]
    fn multipart_body_has_the_wav_and_fields() {
        let (body, ct) = multipart_wav(b"RIFFdata".to_vec());
        let boundary = ct.strip_prefix("multipart/form-data; boundary=").unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.starts_with(&format!("--{boundary}\r\n")));
        assert!(text.ends_with(&format!("\r\n--{boundary}--\r\n")));
        assert!(text.contains("name=\"temperature\"\r\n\r\n0.0\r\n"));
        assert!(text.contains("name=\"response_format\"\r\n\r\njson\r\n"));
        assert!(
            text.contains("filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFFdata\r\n")
        );
    }

    fn dev_stick() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev-stick")
    }

    /// Starts the real whisper-server from `dev-stick/` on first use, transcribes a test
    /// clip, stops it when idle, and starts it again for the next one.
    /// Run with `cargo test -p prepstick-launcher -- --ignored real_speech`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs dev-stick/ with the speech engine and model"]
    async fn real_speech_engine_starts_on_use_and_stops_when_idle() {
        let paths = prepstick_common::StickPaths::new(dev_stick());
        let manifest = prepstick_common::Manifest::load(&paths.manifest()).unwrap();
        let (entry, model, candidates) =
            SpeechConfig::available(manifest.speech.as_ref(), &paths, None)
                .expect("speech engine and model in dev-stick");
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = config(dir.path(), model, candidates);
        cfg.entry = entry;
        let m = SpeechManager::new(cfg);
        assert_eq!(m.state(), SpeechState::Stopped);
        assert!(!m.is_running().await);
        let wav_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../evals/voice/audio/v08.wav");
        let wav = std::fs::read(wav_path).unwrap();
        let text = m.transcribe(wav.clone()).await.unwrap();
        assert!(text.to_lowercase().contains("carbon monoxide"), "{text}");
        assert_eq!(m.state(), SpeechState::Ready);
        assert!(m.is_running().await);
        assert!(dir.path().join(PID_FILE).is_file());
        // Not idle long enough yet.
        assert!(!m.stop_if_idle().await);
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(m.stop_if_idle().await);
        assert!(!m.is_running().await);
        assert_eq!(m.state(), SpeechState::Stopped);
        assert!(!dir.path().join(PID_FILE).exists());
        // The next use starts it again (the model check is cached for the session).
        let again = m.transcribe(wav).await.unwrap();
        assert!(again.to_lowercase().contains("carbon monoxide"));
        m.shutdown().await;
        assert!(!m.is_running().await);
    }

    #[test]
    fn device_and_threads() {
        assert_eq!(device_for("macos", "aarch64"), SpeechDevice::Gpu);
        assert_eq!(device_for("macos", "x86_64"), SpeechDevice::Cpu);
        assert_eq!(device_for("windows", "x86_64"), SpeechDevice::Cpu);
        assert_eq!(threads_for(16), 4);
        assert_eq!(threads_for(2), 2);
        assert_eq!(threads_for(0), 1);
    }
}
