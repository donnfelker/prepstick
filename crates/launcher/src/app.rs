//! Startup, the engine supervisor, and the control loop.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Context;
use prepstick_common::{
    ControlEvent, DataPaths, EmbeddingEntry, EngineBackend, EngineState, Manifest, ModelEntry,
    Settings, StickPaths, Tier,
};
use prepstick_server::AppConfig;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::backend;
use crate::cli::Cli;
use crate::engine::{self, EngineJob};
use crate::hardware;
use crate::instance;
use crate::integrity::{self, Verdict};
use crate::logging::{self, SharedLog};
use crate::model_cache;
use crate::procguard;
use crate::profile;
use crate::selection;
use crate::speech;
use crate::updates;

pub const MSG_CHECKING: &str = "Checking model files";
pub const MSG_COPYING: &str = "Copying the model to this computer";
pub const MSG_CHECKING_COPY: &str = "Checking the copy on this computer";
pub const MSG_CHECKING_VISION: &str = "Checking the photo reader";
pub const MSG_NO_ENGINE: &str =
    "Prep Stick has no engine for this computer, so chat is off. The library still works.";
pub const MSG_NO_MANIFEST: &str = "Prep Stick could not read its model list (models/manifest.json), so chat is off. The library still works.";
const REMOVAL_POLL: Duration = Duration::from_secs(2);

/// 32 random bytes from the thread-local CSPRNG (ChaCha seeded from the OS), as hex.
pub fn session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::fill(&mut bytes);
    hex::encode(bytes)
}

/// Everything the engine task needs, shared across model switches.
pub struct EngineContext {
    pub paths: StickPaths,
    pub data: DataPaths,
    pub manifest: Manifest,
    pub order: Vec<EngineBackend>,
    pub forced: Option<EngineBackend>,
    pub exe_dir: Option<PathBuf>,
    pub arch: String,
    pub engine_log: Option<SharedLog>,
    /// Where the local model copy goes (`None` to disable).
    pub local_cache: Option<PathBuf>,
    /// Engine API key (the session token; see `EngineJob::api_key`).
    pub api_key: Option<String>,
}

impl EngineContext {
    fn pid_file(&self) -> PathBuf {
        self.data.dir.join("engine.pid")
    }
}

/// Run a blocking job that can be stopped through an `AtomicBool`. `None` if cancelled.
async fn blocking_cancellable<T: Send + 'static>(
    cancel: &CancellationToken,
    f: impl FnOnce(&AtomicBool) -> T + Send + 'static,
) -> Option<T> {
    let flag = Arc::new(AtomicBool::new(false));
    let inner = flag.clone();
    let mut handle = tokio::task::spawn_blocking(move || f(&inner));
    tokio::select! {
        r = &mut handle => r.ok(),
        _ = cancel.cancelled() => {
            flag.store(true, Ordering::Relaxed);
            let _ = handle.await;
            None
        }
    }
}

fn loading(model_id: &str, progress: f32, message: &str) -> EngineState {
    EngineState::Loading {
        model_id: model_id.to_string(),
        progress: Some(progress),
        message: message.to_string(),
    }
}

/// Verify a file, publishing progress. `None` means cancelled.
async fn verify_file(
    path: PathBuf,
    model: &ModelEntry,
    cache_file: PathBuf,
    message: &'static str,
    state: &watch::Sender<EngineState>,
    cancel: &CancellationToken,
) -> Option<std::io::Result<Verdict>> {
    state.send_replace(loading(&model.id, 0.0, message));
    let tx = state.clone();
    let (id, sha, size) = (model.id.clone(), model.sha256.clone(), model.size_bytes);
    blocking_cancellable(cancel, move |flag| {
        integrity::verify(&path, &sha, size, &cache_file, flag, |p| {
            tx.send_replace(loading(&id, p, message));
        })
    })
    .await
}

/// Copy the model to the local cache and verify the copy. Falls back to `None` (run
/// from the stick) on any problem.
async fn local_copy(
    ctx: &EngineContext,
    src: &Path,
    model: &ModelEntry,
    state: &watch::Sender<EngineState>,
    cancel: &CancellationToken,
) -> Option<PathBuf> {
    let dir = ctx.local_cache.clone()?;
    if std::fs::create_dir_all(&dir).is_err() {
        tracing::warn!("cannot create {}", dir.display());
        return None;
    }
    let dest = dir.join(&model.file);
    if model_cache::needs_copy(model.size_bytes, &dest) {
        if !model_cache::has_room(profile::free_space(&dir), model.size_bytes) {
            tracing::warn!("not enough room on this computer to copy the model; using the stick");
            return None;
        }
        state.send_replace(loading(&model.id, 0.0, MSG_COPYING));
        let tx = state.clone();
        let id = model.id.clone();
        let (src, d) = (src.to_path_buf(), dir.clone());
        match blocking_cancellable(cancel, move |flag| {
            model_cache::copy_model(&src, &d, flag, |p| {
                tx.send_replace(loading(&id, p, MSG_COPYING));
            })
        })
        .await?
        {
            Ok(_) => {}
            Err(e) => {
                tracing::warn!("copying the model failed: {e}; using the stick");
                return None;
            }
        }
    }
    let cache_file = dir.join(integrity::CACHE_FILE);
    match verify_file(
        dest.clone(),
        model,
        cache_file,
        MSG_CHECKING_COPY,
        state,
        cancel,
    )
    .await?
    {
        Ok(Verdict::Ok { .. }) => Some(dest),
        other => {
            tracing::warn!("local model copy failed its check ({other:?}); using the stick");
            let _ = std::fs::remove_file(&dest);
            None
        }
    }
}

/// Verify, optionally copy, then supervise the engine for `model`.
pub async fn prepare_and_run(
    ctx: Arc<EngineContext>,
    model: ModelEntry,
    state: watch::Sender<EngineState>,
    cancel: CancellationToken,
) {
    let repair = &ctx.manifest.repair_url;
    let stick_path = ctx.paths.model_file(&model.file);
    let cache_file = ctx.data.dir.join(integrity::CACHE_FILE);
    let Some(verdict) = verify_file(
        stick_path.clone(),
        &model,
        cache_file,
        MSG_CHECKING,
        &state,
        &cancel,
    )
    .await
    else {
        return;
    };
    let message = match verdict {
        Ok(Verdict::Ok { hashed }) => {
            tracing::info!(model = model.id, hashed, "model file verified");
            None
        }
        Ok(Verdict::Cancelled) => return,
        Ok(Verdict::Missing) => Some(integrity::missing_message(&model.file, repair)),
        Ok(Verdict::Mismatch) => Some(integrity::mismatch_message(&model.file, repair)),
        Err(e) => {
            tracing::error!("cannot read {}: {e}", stick_path.display());
            Some(integrity::mismatch_message(&model.file, repair))
        }
    };
    if let Some(message) = message {
        tracing::error!("{message}");
        state.send_replace(EngineState::Failed { message });
        return;
    }

    let mut model_path = stick_path;
    if Settings::load(&ctx.data.settings()).cache_model_locally {
        if let Some(p) = local_copy(&ctx, &model_path, &model, &state, &cancel).await {
            model_path = p;
        }
        if cancel.is_cancelled() {
            return;
        }
    }

    let candidates = backend::resolve(
        &ctx.order,
        ctx.forced,
        &ctx.paths,
        ctx.exe_dir.as_deref(),
        backend::is_runnable,
    );
    if candidates.is_empty() {
        tracing::error!(
            "no engine build found under {} for {:?} (forced: {:?})",
            ctx.paths.bin().display(),
            ctx.order,
            ctx.forced
        );
        state.send_replace(EngineState::Failed {
            message: MSG_NO_ENGINE.into(),
        });
        return;
    }
    let Some(mmproj) = check_projector(&ctx, &model, &state, &cancel).await else {
        return;
    };
    let load_bytes = model.size_bytes
        + mmproj
            .as_ref()
            .and(model.mmproj.as_ref())
            .map_or(0, |p| p.size_bytes);
    let health_timeout = engine::health_timeout(load_bytes);
    let job = EngineJob {
        health_timeout,
        model,
        model_path,
        candidates,
        arch: ctx.arch.clone(),
        engine_log: ctx.engine_log.clone(),
        pid_file: ctx.pid_file(),
        api_key: ctx.api_key.clone(),
        kind: engine::EngineKind::Chat,
        mmproj,
    };
    engine::supervise(job, state, cancel).await;
}

/// Verify the model's vision projector, if the manifest lists one. `None` means
/// cancelled; `Some(None)` means no photos (none listed, missing, or a bad checksum:
/// chat still runs, without vision); `Some(Some(path))` is the checked file.
async fn check_projector(
    ctx: &EngineContext,
    model: &ModelEntry,
    state: &watch::Sender<EngineState>,
    cancel: &CancellationToken,
) -> Option<Option<PathBuf>> {
    let Some(p) = &model.mmproj else {
        return Some(None);
    };
    let path = ctx.paths.model_file(&p.file);
    let cache_file = ctx.data.dir.join(integrity::CACHE_FILE);
    let entry = p.as_model_entry(&model.id);
    let verdict = verify_file(
        path.clone(),
        &entry,
        cache_file,
        MSG_CHECKING_VISION,
        state,
        cancel,
    )
    .await?;
    match verdict {
        Ok(Verdict::Ok { hashed }) => {
            tracing::info!(model = model.id, hashed, "vision projector verified");
            Some(Some(path))
        }
        Ok(Verdict::Cancelled) => None,
        other => {
            tracing::warn!(
                "vision projector {} failed its check ({other:?}); photos are off",
                path.display()
            );
            Some(None)
        }
    }
}

/// Verify the embedding model, then supervise its engine (hybrid search). Failures
/// only turn hybrid search off: the app searches by keyword.
pub async fn run_embedding(
    ctx: Arc<EngineContext>,
    entry: EmbeddingEntry,
    engine_log: Option<SharedLog>,
    state: watch::Sender<EngineState>,
    cancel: CancellationToken,
) {
    let model = entry.as_model_entry();
    let path = ctx.paths.model_file(&model.file);
    let cache_file = ctx.data.dir.join(integrity::CACHE_FILE);
    match verify_file(
        path.clone(),
        &model,
        cache_file,
        MSG_CHECKING,
        &state,
        &cancel,
    )
    .await
    {
        None | Some(Ok(Verdict::Cancelled)) => return,
        Some(Ok(Verdict::Ok { .. })) => {}
        Some(other) => {
            tracing::warn!(
                "embedding model {} failed its check ({other:?}); keyword search only",
                path.display()
            );
            state.send_replace(EngineState::Failed {
                message: "The search model failed its check.".into(),
            });
            return;
        }
    }
    let candidates = backend::resolve(
        &ctx.order,
        ctx.forced,
        &ctx.paths,
        ctx.exe_dir.as_deref(),
        backend::is_runnable,
    );
    if candidates.is_empty() {
        state.send_replace(EngineState::Failed {
            message: MSG_NO_ENGINE.into(),
        });
        return;
    }
    let job = EngineJob {
        health_timeout: engine::health_timeout(model.size_bytes),
        model_path: path,
        model,
        candidates,
        arch: ctx.arch.clone(),
        engine_log,
        pid_file: ctx.data.dir.join(EMBED_PID_FILE),
        api_key: ctx.api_key.clone(),
        kind: engine::EngineKind::Embedding,
        mmproj: None,
    };
    engine::supervise(job, state, cancel).await;
}

/// PID file of the embedding engine, beside `engine.pid`.
pub const EMBED_PID_FILE: &str = "embed-engine.pid";

/// Owns the running engine task and swaps it on model switches.
pub struct Supervisor {
    ctx: Arc<EngineContext>,
    state: watch::Sender<EngineState>,
    running: Option<(CancellationToken, JoinHandle<()>)>,
}

impl Supervisor {
    pub fn new(ctx: Arc<EngineContext>, state: watch::Sender<EngineState>) -> Self {
        Self {
            ctx,
            state,
            running: None,
        }
    }

    pub async fn start(&mut self, model: ModelEntry) {
        self.stop().await;
        tracing::info!(model = model.id, "starting model");
        let cancel = CancellationToken::new();
        let task = tokio::spawn(prepare_and_run(
            self.ctx.clone(),
            model,
            self.state.clone(),
            cancel.clone(),
        ));
        self.running = Some((cancel, task));
    }

    pub async fn stop(&mut self) {
        if let Some((cancel, task)) = self.running.take() {
            cancel.cancel();
            if tokio::time::timeout(Duration::from_secs(10), task)
                .await
                .is_err()
            {
                tracing::warn!("engine task did not stop within 10 s");
            }
        }
    }
}

/// Ctrl-c everywhere, plus SIGTERM and SIGHUP on macOS and Linux.
struct ShutdownSignals {
    #[cfg(unix)]
    term: tokio::signal::unix::Signal,
    #[cfg(unix)]
    hup: tokio::signal::unix::Signal,
}

impl ShutdownSignals {
    fn new() -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            Ok(Self {
                term: signal(SignalKind::terminate())?,
                hup: signal(SignalKind::hangup())?,
            })
        }
        #[cfg(not(unix))]
        Ok(Self {})
    }

    async fn wait(&mut self) {
        #[cfg(unix)]
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = self.term.recv() => {}
            _ = self.hup.recv() => {}
        }
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn open_browser(url: &str) {
    if let Err(e) = open::that_detached(url) {
        tracing::warn!("could not open the browser: {e}");
        // Shown only when there is a terminal; the address is a per-session secret.
        eprintln!("Open this address in your browser: {url}");
    }
}

/// Start-up options for a start in the same process after `--apply`.
#[derive(Default)]
pub struct StartOptions {
    /// Called with the app's address instead of opening the browser (the Update screen
    /// already open goes there).
    pub on_url: Option<Box<dyn FnOnce(String) + Send>>,
    /// Do not offer update files (one was just applied).
    pub skip_update_offer: bool,
}

pub async fn run(cli: Cli) -> anyhow::Result<()> {
    run_with(cli, StartOptions::default()).await
}

pub async fn run_with(cli: Cli, mut opts: StartOptions) -> anyhow::Result<()> {
    let paths = match StickPaths::discover(cli.stick_root.clone()) {
        Ok(p) => p,
        Err(e) => {
            logging::init(&std::env::temp_dir().join("prepstick-logs"), &cli.log_level);
            tracing::error!("{e}");
            return Err(e.into());
        }
    };

    let profile = profile::choose(
        &paths.data(),
        &std::env::temp_dir(),
        profile::probe_writable,
        profile::free_space,
    );
    let log_path = logging::init(&profile.data.logs(), &cli.log_level);
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        root = %paths.root.display(),
        data = %profile.data.dir.display(),
        log = ?log_path,
        "Prep Stick starting"
    );
    let stick_info = updates::stick_info(&paths);
    tracing::info!(
        version = stick_info.version,
        built = ?stick_info.built,
        source = stick_info.source,
        "stick version"
    );
    let update_scan = updates::scan_at_start(&paths, &stick_info).await;
    let updates_found = update_scan.as_ref().map(updates::rows).unwrap_or_default();

    if let Some(w) = &profile.warning {
        tracing::warn!("{w}");
    } else if profile
        .free_bytes
        .is_some_and(|f| f < profile::LOW_FREE_BYTES)
    {
        tracing::warn!(
            "the stick is almost full ({:?} bytes free)",
            profile.free_bytes
        );
    }
    // One copy per data folder: a second launch opens the running one instead.
    let mut instance = match instance::acquire(&profile.data.dir) {
        Ok(instance::Acquire::Owner(lock)) => Some(lock),
        Ok(instance::Acquire::Running { url }) => {
            tracing::info!("Prep Stick is already running from this stick; opening it");
            match url {
                Some(url) if cli.no_browser => println!("Open Prep Stick at {url}"),
                Some(url) => open_browser(&url),
                None => tracing::warn!("another copy holds the lock but has not shown its address"),
            }
            return Ok(());
        }
        Err(e) => {
            tracing::warn!("no single-instance lock ({e}); continuing without it");
            None
        }
    };
    // An update that stopped leaves the stick part old, part new: finish it before
    // starting, from the staged files or by handing off to its update file again.
    let resumed = match updates::handle_journal(&paths, &profile.data.dir, cli.no_browser).await? {
        updates::JournalFlow::Nothing => false,
        updates::JournalFlow::Finished => true,
        updates::JournalFlow::Restart => return Ok(()),
        updates::JournalFlow::HandOff(h) => {
            drop(instance.take());
            return updates::run_hand_off(h, None).await;
        }
    };
    // The stick is the new version now: read it and scan again.
    let (stick_info, update_scan, updates_found) = if resumed {
        let info = updates::stick_info(&paths);
        let scan = updates::scan_at_start(&paths, &info).await;
        let rows = scan.as_ref().map(updates::rows).unwrap_or_default();
        (info, scan, rows)
    } else {
        (stick_info, update_scan, updates_found)
    };
    let mut update_screen = None;
    // An update file to offer: the Update screen, before anything else starts.
    if !opts.skip_update_offer
        && let Some(scan) = &update_scan
    {
        match updates::offer(&paths, scan, &stick_info, &profile.data.dir, cli.no_browser).await? {
            updates::Flow::Continue(s) => update_screen = s,
            updates::Flow::HandOff(h, s) => {
                drop(instance.take());
                return updates::run_hand_off(h, s).await;
            }
        }
    }
    // Prep Stick starts and data/ may change: a backup made by an update that stopped
    // is no longer the data as it is, so the next update makes a new one.
    prepstick_apply::backup::forget_made(&paths.root);
    procguard::kill_stale(&profile.data.dir.join("engine.pid"));
    procguard::kill_stale(&profile.data.dir.join(EMBED_PID_FILE));
    procguard::kill_stale(&profile.data.dir.join(speech::PID_FILE));

    let (host, accel) = tokio::task::spawn_blocking(hardware::detect)
        .await
        .context("hardware detection")?;
    let host_tier = Tier::from_ram_bytes(host.total_ram_bytes);
    tracing::info!(
        os = host.os,
        arch = host.arch,
        os_version = ?host.os_version,
        cpu = host.cpu_brand,
        avx2 = host.cpu_features.avx2,
        neon = host.cpu_features.neon,
        ram = host.total_ram_bytes,
        gpus = ?host.gpus,
        ?accel,
        tier = host_tier.label(),
        "host detected"
    );

    let manifest = match Manifest::load(&paths.manifest()) {
        Ok(mut m) => {
            // A model from an add-on that is not on this stick (the Large model) is not
            // offered; the stick's release.json says which files it should hold.
            if let Some(r) = std::fs::read(paths.release_file())
                .ok()
                .and_then(|b| prepstick_common::release::Release::parse(&b).ok())
            {
                for id in m.drop_models_not_installed(&r, &paths.models()) {
                    tracing::info!(model = id, "model not on this stick (add-on not installed)");
                }
            }
            Some(m)
        }
        Err(e) => {
            tracing::error!("{e}");
            None
        }
    };
    let settings = Settings::load(&profile.data.settings());
    let initial_model = manifest.as_ref().and_then(|m| {
        selection::choose_model(
            m,
            host_tier,
            cli.model.as_deref(),
            settings.model_id.as_deref(),
        )
        .cloned()
    });
    let initial_state = match (&manifest, &initial_model) {
        (None, _) => EngineState::Failed {
            message: MSG_NO_MANIFEST.into(),
        },
        (Some(_), None) => EngineState::NoModel,
        (Some(_), Some(_)) => EngineState::NotStarted,
    };

    let (state_tx, state_rx) = watch::channel(initial_state);
    let (control_tx, mut control_rx) = mpsc::channel::<ControlEvent>(16);
    let engine_log = logging::open_shared(
        &profile.data.logs().join("engine.log"),
        logging::ENGINE_LOG_CAP,
    )
    .map_err(|e| tracing::warn!("cannot open engine.log: {e}"))
    .ok();

    // Hybrid search: an embedding engine beside the chat engine, when the stick has the
    // model and the library vectors and the setting is on.
    let embedding_entry = manifest
        .as_ref()
        .and_then(|m| m.embedding.clone())
        .filter(|_| settings.hybrid_search)
        .filter(|_| paths.has_library_vectors());
    let embed_channel = embedding_entry
        .as_ref()
        .map(|_| watch::channel(EngineState::NotStarted));

    // Voice input: offered when the stick has the speech model and an engine for this
    // computer; the engine itself starts on first use (`speech.rs`).
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let speech_manager = manifest
        .as_ref()
        .and_then(|m| {
            speech::SpeechConfig::available(m.speech.as_ref(), &paths, exe_dir.as_deref())
        })
        .map(|(entry, model_path, candidates)| {
            tracing::info!(model = entry.id, "voice input available");
            let log = logging::open_shared(
                &profile.data.logs().join("speech-engine.log"),
                logging::ENGINE_LOG_CAP,
            )
            .map_err(|e| tracing::warn!("cannot open speech-engine.log: {e}"))
            .ok();
            speech::SpeechManager::new(speech::SpeechConfig {
                entry,
                model_path,
                candidates,
                hash_cache: profile.data.dir.join(integrity::CACHE_FILE),
                pid_file: profile.data.dir.join(speech::PID_FILE),
                log,
                device: speech::device_for(&host.os, &host.arch),
                threads: speech::threads_for(
                    std::thread::available_parallelism().map_or(4, |n| n.get()),
                ),
                idle: speech::IDLE_STOP,
                health_timeout: speech::HEALTH_TIMEOUT,
                request_timeout: speech::REQUEST_TIMEOUT,
            })
        });
    let speech_watch = speech_manager
        .clone()
        .map(|m| tokio::spawn(m.run_idle_watch()));

    let token = session_token();
    let token_for_embed = token.clone();
    let server = prepstick_server::start(AppConfig {
        paths: paths.clone(),
        data_dir: profile.data.dir.clone(),
        profile_warning: profile.warning.clone(),
        stick: prepstick_common::StickStatus {
            info: stick_info,
            updates_found,
        },
        session_token: token.clone(),
        host: host.clone(),
        host_tier,
        manifest: manifest.clone(),
        engine: state_rx,
        embedding: embed_channel.as_ref().map(|(_, rx)| rx.clone()),
        control: control_tx,
        speech: speech_manager
            .clone()
            .map(|m| m as Arc<dyn prepstick_common::speech::SpeechService>),
        port: cli.port,
    })
    .await
    .context("starting the app server")?;
    tracing::info!("app server on {}", server.addr);
    if let Some(lock) = &instance {
        lock.publish(&server.browser_url());
    }
    // The server shows its own loading screen, so open the browser before the engine is up.
    if let Some(on_url) = opts.on_url.take() {
        on_url(server.browser_url());
    } else if let Some(screen) = &update_screen {
        // The Update screen is open in the browser: it goes to the app.
        screen.redirect_then_stop(server.browser_url());
    } else if cli.no_browser {
        // Printed, not logged: the URL carries the session token, which stays out of log files.
        println!("Open Prep Stick at {}", server.browser_url());
    } else {
        open_browser(&server.browser_url());
    }

    let mut supervisor = manifest.clone().map(|manifest| {
        Supervisor::new(
            Arc::new(EngineContext {
                paths: paths.clone(),
                data: profile.data.clone(),
                manifest,
                order: backend::preferred_order(&host.os, accel, host.cpu_features.avx2),
                forced: cli.backend,
                exe_dir: std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(Path::to_path_buf)),
                arch: host.arch.clone(),
                engine_log,
                local_cache: model_cache::cache_dir(),
                api_key: Some(token),
            }),
            state_tx.clone(),
        )
    });
    if let (Some(sup), Some(model)) = (supervisor.as_mut(), initial_model) {
        sup.start(model).await;
    }
    let embed_cancel = CancellationToken::new();
    let embed_task = match (embedding_entry, embed_channel, manifest.clone()) {
        (Some(entry), Some((tx, _)), Some(manifest)) => {
            tracing::info!(
                model = entry.id,
                "starting the search model (hybrid search)"
            );
            let log = logging::open_shared(
                &profile.data.logs().join("embed-engine.log"),
                logging::ENGINE_LOG_CAP,
            )
            .map_err(|e| tracing::warn!("cannot open embed-engine.log: {e}"))
            .ok();
            let ctx = Arc::new(EngineContext {
                paths: paths.clone(),
                data: profile.data.clone(),
                manifest,
                order: backend::preferred_order(&host.os, accel, host.cpu_features.avx2),
                forced: cli.backend,
                exe_dir: std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(Path::to_path_buf)),
                arch: host.arch.clone(),
                engine_log: None,
                local_cache: None,
                api_key: Some(token_for_embed.clone()),
            });
            Some(tokio::spawn(run_embedding(
                ctx,
                entry,
                log,
                tx,
                embed_cancel.clone(),
            )))
        }
        _ => None,
    };

    let mut signals = ShutdownSignals::new().context("installing signal handlers")?;
    let watch_removal = paths.manifest().is_file();
    let mut removal = tokio::time::interval(REMOVAL_POLL);
    removal.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            ev = control_rx.recv() => match ev {
                Some(ControlEvent::SwitchModel { model_id }) => {
                    let pick = manifest
                        .as_ref()
                        .and_then(|m| selection::runnable(m, host_tier, &model_id))
                        .cloned();
                    match (pick, supervisor.as_mut()) {
                        (Some(model), Some(sup)) => sup.start(model).await,
                        _ => tracing::warn!("ignoring switch to {model_id}: not runnable here"),
                    }
                }
                Some(ControlEvent::Quit) => {
                    tracing::info!("quit requested");
                    break;
                }
                None => {
                    tracing::warn!("app server dropped its control channel");
                    break;
                }
            },
            _ = signals.wait() => {
                tracing::info!("stop signal received");
                break;
            }
            _ = removal.tick(), if watch_removal => {
                if !paths.manifest().exists() {
                    tracing::warn!("the stick was removed; stopping");
                    break;
                }
            }
        }
    }

    if let Some(sup) = supervisor.as_mut() {
        sup.stop().await;
    }
    embed_cancel.cancel();
    if let Some(task) = embed_task
        && tokio::time::timeout(Duration::from_secs(10), task)
            .await
            .is_err()
    {
        tracing::warn!("search model task did not stop within 10 s");
    }
    if let Some(m) = &speech_manager {
        m.shutdown().await;
    }
    if let Some(task) = speech_watch {
        let _ = task.await;
    }
    state_tx.send_replace(EngineState::NotStarted);
    if let Err(e) = server.shutdown().await {
        tracing::warn!("app server shutdown: {e}");
    }
    tracing::info!("Prep Stick stopped");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_64_hex_and_random() {
        let a = session_token();
        let b = session_token();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    /// A listed, present, matching projector is used; a missing or changed one turns
    /// photos off without failing the model; no listing means no photos.
    #[tokio::test]
    async fn projector_check_turns_photos_off_on_problems() {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir().unwrap();
        let paths = StickPaths::new(dir.path().join("stick"));
        std::fs::create_dir_all(paths.model_file("x").parent().unwrap()).unwrap();
        std::fs::write(paths.model_file("p.gguf"), b"projector").unwrap();
        let good = hex::encode(Sha256::digest(b"projector"));
        let data = DataPaths::new(dir.path().join("data"));
        std::fs::create_dir_all(&data.dir).unwrap();
        let ctx = EngineContext {
            paths: paths.clone(),
            data,
            manifest: Manifest {
                version: 1,
                repair_url: String::new(),
                models: vec![],
                embedding: None,
                speech: None,
            },
            order: vec![],
            forced: None,
            exe_dir: None,
            arch: "x86_64".into(),
            engine_log: None,
            local_cache: None,
            api_key: None,
        };
        let (tx, _rx) = watch::channel(EngineState::NotStarted);
        let cancel = CancellationToken::new();
        let with = |file: &str, sha: &str| ModelEntry {
            mmproj: Some(prepstick_common::ProjectorEntry {
                file: file.into(),
                sha256: sha.into(),
                size_bytes: 9,
                license: "Apache-2.0".into(),
            }),
            ..crate::selection::tests::entry("m", Tier::Standard)
        };
        let none = crate::selection::tests::entry("m", Tier::Standard);
        assert_eq!(check_projector(&ctx, &none, &tx, &cancel).await, Some(None));
        assert_eq!(
            check_projector(&ctx, &with("p.gguf", &good), &tx, &cancel).await,
            Some(Some(paths.model_file("p.gguf")))
        );
        assert_eq!(
            check_projector(&ctx, &with("missing.gguf", &good), &tx, &cancel).await,
            Some(None)
        );
        let bad = "0".repeat(64);
        assert_eq!(
            check_projector(&ctx, &with("p.gguf", &bad), &tx, &cancel).await,
            Some(None)
        );
    }

    fn dev_stick() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev-stick")
    }

    /// Starts the real engine from `dev-stick/` and waits for Ready.
    /// Run with `cargo test -p prepstick-launcher -- --ignored real_engine`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs dev-stick/ with a real engine and model"]
    async fn real_engine_reaches_ready() {
        let paths = StickPaths::new(dev_stick());
        let manifest = Manifest::load(&paths.manifest()).expect("dev-stick manifest");
        let model = manifest.models.first().expect("a model").clone();
        let data_dir = tempfile::tempdir().unwrap();
        let data = DataPaths::new(data_dir.path());
        let (host, accel) = hardware::detect();
        let key = session_token();
        let ctx = Arc::new(EngineContext {
            order: backend::preferred_order(&host.os, accel, host.cpu_features.avx2),
            paths,
            data: data.clone(),
            manifest,
            forced: None,
            exe_dir: None,
            arch: host.arch.clone(),
            engine_log: logging::open_shared(&data.logs().join("engine.log"), 1 << 20).ok(),
            local_cache: None,
            api_key: Some(key.clone()),
        });
        let (tx, mut rx) = watch::channel(EngineState::NotStarted);
        let cancel = CancellationToken::new();
        let task = tokio::spawn(prepare_and_run(ctx, model, tx, cancel.clone()));
        let mut saw_checking = false;
        let ready = tokio::time::timeout(Duration::from_secs(600), async {
            loop {
                rx.changed().await.unwrap();
                let s = rx.borrow().clone();
                match s {
                    EngineState::Loading { ref message, .. } if message == MSG_CHECKING => {
                        saw_checking = true
                    }
                    EngineState::Ready { .. } => return s,
                    EngineState::Failed { .. } => panic!("engine failed: {s:?}"),
                    _ => {}
                }
            }
        })
        .await
        .expect("ready in time");
        assert!(saw_checking);
        let url = ready.base_url().unwrap().to_string();
        let body = reqwest::get(format!("{url}/health")).await.unwrap();
        assert!(body.status().is_success());
        // The API needs the key; /health does not.
        let client = reqwest::Client::new();
        let models = format!("{url}/v1/models");
        let denied = client.get(&models).send().await.unwrap();
        assert_eq!(denied.status().as_u16(), 401);
        let allowed = client.get(&models).bearer_auth(&key).send().await.unwrap();
        assert!(allowed.status().is_success());
        assert!(data.dir.join(integrity::CACHE_FILE).is_file());
        cancel.cancel();
        task.await.unwrap();
        // The engine is gone after cancel.
        assert!(reqwest::get(format!("{url}/health")).await.is_err());
    }
}
