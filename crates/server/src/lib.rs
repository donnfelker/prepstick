//! Local app server (axum). Serves the embedded UI and the API in `docs/api.md`.
//!
//! CONTRACT (owned by the server agent; the launcher builds against these signatures).

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Context;
use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, patch, post};
use axum::serve::ListenerExt;
use prepstick_common::{
    ControlEvent, DataPaths, EngineState, HostInfo, Manifest, Settings, StickPaths, Tier,
};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

mod answer_filter;
mod api;
mod assets;
mod auth;
pub mod browse;
mod chat;
mod db;
mod engine;
mod error;
pub mod guard;
mod hybrid;
mod images;
pub mod judge;
mod lan;
mod lan_api;
pub mod library_backend;
mod lock_api;
mod maps_api;
mod notes;
mod originals;
mod photo_rules;
mod state;
mod transcribe;
mod vault;

pub use browse::{BrowseArticle, BrowseCategory, BrowsePage, BrowseQuery};
pub use library_backend::{AnswerTools, LibraryBackend, RealLibrary};

use state::AppState;

pub struct AppConfig {
    pub paths: StickPaths,
    /// Usually `paths.data().dir`; a temp folder when the stick is read-only or full.
    pub data_dir: PathBuf,
    /// Shown in the UI when `data_dir` is a temporary profile.
    pub profile_warning: Option<String>,
    /// The stick's version and build date, and update files found at start.
    pub stick: prepstick_common::StickStatus,
    /// Random per-session token. Required on every request (see docs/api.md).
    pub session_token: String,
    pub host: HostInfo,
    /// Tier from detected RAM, before any user override.
    pub host_tier: Tier,
    /// `None` when `models/manifest.json` is missing or invalid.
    pub manifest: Option<Manifest>,
    /// Published by the launcher.
    pub engine: watch::Receiver<EngineState>,
    /// The embedding engine for hybrid search, when the launcher runs one.
    pub embedding: Option<watch::Receiver<EngineState>>,
    /// Model switches and Quit go back to the launcher.
    pub control: mpsc::Sender<ControlEvent>,
    /// Speech to text for voice input (`POST /api/transcribe`). `None`: this stick or
    /// computer has no speech engine, and the UI shows no microphone.
    pub speech: Option<Arc<dyn prepstick_common::speech::SpeechService>>,
    /// 0 picks a random free port. Always binds 127.0.0.1.
    pub port: u16,
}

/// Extra knobs, mostly for tests. `start` uses the defaults.
pub struct ServerOptions {
    /// Use this library instead of opening `library/index/`.
    pub library: Option<Arc<dyn LibraryBackend>>,
    /// Use this danger list instead of reading `library/hazards.json`.
    pub hazards: Option<prepstick_library::hazards::HazardList>,
    /// Quit when heartbeats stop for this long (after the first one), when the last
    /// heartbeat said the page was visible or closing. Default 30 s.
    pub heartbeat_timeout: Duration,
    /// The same, when the last heartbeat said the page was hidden. Browsers slow or stop
    /// timers in background tabs, so this is much longer. Default 1 hour.
    pub hidden_heartbeat_timeout: Duration,
    /// Phone access: the port tried first ([`DEFAULT_LAN_PORT`]); 0 picks a free one.
    pub lan_port: u16,
    /// Phone access: use these addresses instead of this computer's private IPv4
    /// addresses (tests pass `127.0.0.1`).
    pub lan_addresses: Option<Vec<Ipv4Addr>>,
    /// How long a pairing code works. Default 5 minutes.
    pub pairing_code_ttl: Duration,
    /// Argon2id parameters for a new passphrase. Default [`DEFAULT_KDF`]; tests use
    /// [`TEST_KDF`] because debug builds run Argon2 slowly.
    pub lock_kdf: KdfParams,
    /// The length of one auto-lock minute. Default 60 s; tests shorten it.
    pub auto_lock_minute: Duration,
}

pub use lan::{CODE_MAX_WRONG, DEFAULT_LAN_PORT, PAIR_TRIES_PER_MINUTE};
pub use vault::{DEFAULT_KDF, KdfParams, TEST_KDF};

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            library: None,
            hazards: None,
            heartbeat_timeout: Duration::from_secs(30),
            hidden_heartbeat_timeout: Duration::from_secs(60 * 60),
            lan_port: DEFAULT_LAN_PORT,
            lan_addresses: None,
            pairing_code_ttl: lan::CODE_TTL,
            lock_kdf: DEFAULT_KDF,
            auto_lock_minute: Duration::from_secs(60),
        }
    }
}

pub struct RunningServer {
    pub addr: SocketAddr,
    token: String,
    state: Arc<AppState>,
    serve: JoinHandle<()>,
    stop_serving: CancellationToken,
    background: Vec<JoinHandle<()>>,
}

impl RunningServer {
    /// `http://127.0.0.1:<port>/?token=<token>`: what the launcher opens in the browser.
    pub fn browser_url(&self) -> String {
        format!(
            "http://127.0.0.1:{}/?token={}",
            self.addr.port(),
            self.token
        )
    }

    /// Stop accepting requests, finish in-flight writes, close SQLite cleanly.
    pub async fn shutdown(self) -> anyhow::Result<()> {
        // End chat streams first: each saves its partial answer as "stopped".
        self.state.shutdown.cancel();
        self.state.lan.disable().await;
        self.state.tasks.close();
        if tokio::time::timeout(Duration::from_secs(5), self.state.tasks.wait())
            .await
            .is_err()
        {
            tracing::warn!("chat answers did not finish saving in time");
        }
        self.stop_serving.cancel();
        let mut serve = self.serve;
        if tokio::time::timeout(Duration::from_secs(3), &mut serve)
            .await
            .is_err()
        {
            tracing::warn!("open requests did not finish in time; closing them");
            serve.abort();
        }
        for task in self.background {
            task.abort();
        }
        let db = Arc::clone(&self.state.db);
        tokio::task::spawn_blocking(move || db.close()).await??;
        Ok(())
    }
}

/// Bind and start serving in the background. Returns once the socket is bound.
pub async fn start(config: AppConfig) -> anyhow::Result<RunningServer> {
    start_with(config, ServerOptions::default()).await
}

/// [`start`] with options.
pub async fn start_with(
    config: AppConfig,
    options: ServerOptions,
) -> anyhow::Result<RunningServer> {
    let data = DataPaths::new(&config.data_dir);
    std::fs::create_dir_all(&data.dir)
        .with_context(|| format!("create data folder {}", data.dir.display()))?;
    std::fs::create_dir_all(data.documents())
        .with_context(|| format!("create {}", data.documents().display()))?;

    let db_path = data.app_db();
    let db = tokio::task::spawn_blocking(move || db::Db::open(&db_path)).await??;
    let settings = Settings::load(&data.settings());

    let (library, library_error) = match options.library {
        Some(lib) => (Some(lib), None),
        None => {
            let index = config.paths.library_index_dir();
            let docs = data.documents_index();
            match tokio::task::spawn_blocking(move || RealLibrary::open(&index, &docs)).await {
                Ok(Ok(lib)) => (Some(Arc::new(lib) as Arc<dyn LibraryBackend>), None),
                Ok(Err(e)) => {
                    tracing::error!("library failed to open: {e:#}");
                    (None, Some(format!("{e:#}")))
                }
                Err(e) => {
                    tracing::error!("library failed to open: {e}");
                    (
                        None,
                        Some("the library code stopped unexpectedly".to_string()),
                    )
                }
            }
        }
    };

    if let Some(lib) = library.as_ref().and_then(|l| l.hybrid()) {
        let mut cfg = lib.hybrid_config();
        cfg.enabled = settings.hybrid_search;
        lib.set_hybrid_config(cfg);
        let vectors = config.paths.library_index_dir();
        if config.paths.has_library_vectors() {
            let lib = Arc::clone(&lib);
            match tokio::task::spawn_blocking(move || lib.attach_vectors(&vectors)).await {
                Ok(Ok(meta)) => tracing::info!(
                    model = meta.model.model_id,
                    count = meta.count,
                    files = meta.files.len(),
                    "library vectors loaded"
                ),
                Ok(Err(e)) => tracing::warn!("library vectors not used: {e:#}"),
                Err(e) => tracing::warn!("library vectors not used: {e}"),
            }
        }
    }

    let hazards = match options.hazards {
        Some(h) => h,
        None => {
            let path = config.paths.library_hazards();
            match tokio::task::spawn_blocking(move || {
                prepstick_library::hazards::HazardList::load(&path)
            })
            .await
            {
                Ok(Ok(h)) => {
                    if h.is_empty() {
                        tracing::warn!(
                            "no danger list (library/hazards.json); the self-check runs without one"
                        );
                    }
                    h
                }
                Ok(Err(e)) => {
                    tracing::error!("danger list failed to load: {e:#}");
                    Default::default()
                }
                Err(e) => {
                    tracing::error!("danger list failed to load: {e}");
                    Default::default()
                }
            }
        }
    };

    let maps_paths = config.paths.clone();
    let (maps, maps_error) = tokio::task::spawn_blocking(move || maps_api::open(&maps_paths))
        .await
        .unwrap_or_else(|e| {
            (
                None,
                Some(format!("the map code stopped unexpectedly: {e}")),
            )
        });

    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, config.port))
        .await
        .with_context(|| format!("bind 127.0.0.1:{}", config.port))?;
    let addr = listener.local_addr()?;

    let state = Arc::new(AppState {
        token: config.session_token.clone(),
        port: addr.port(),
        paths: config.paths,
        data: data.clone(),
        profile_warning: config.profile_warning,
        stick: config.stick,
        host: config.host,
        host_tier: config.host_tier,
        manifest: config.manifest,
        engine: config.engine,
        control: config.control,
        speech: config.speech,
        db: Arc::new(db),
        settings: Mutex::new(settings),
        library,
        library_error,
        hazards: Arc::new(hazards),
        maps,
        maps_error,
        http: engine::http_client(&config.session_token)?,
        shutdown: CancellationToken::new(),
        tasks: TaskTracker::new(),
        heartbeat_deadline: Mutex::new(None),
        heartbeat_timeout: options.heartbeat_timeout,
        hidden_heartbeat_timeout: options.hidden_heartbeat_timeout,
        quit_sent: AtomicBool::new(false),
        documents_lock: tokio::sync::Mutex::new(()),
        embed_docs_running: AtomicBool::new(false),
        embed_docs_again: AtomicBool::new(false),
        lan: lan::Lan::new(
            data.dir.join("devices.json"),
            lan::LanOptions {
                preferred_port: options.lan_port,
                addresses: options.lan_addresses,
                code_ttl: options.pairing_code_ttl,
            },
        ),
        last_activity: Mutex::new(std::time::Instant::now()),
        lock_ops: tokio::sync::Mutex::new(()),
        lock_kdf: options.lock_kdf,
        auto_lock_minute: options.auto_lock_minute,
    });

    let app = router(Arc::clone(&state)).layer(axum::Extension(lan::Listener::Loopback));
    let stop_serving = CancellationToken::new();
    let stop = stop_serving.clone();
    let serve = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener.tap_io(no_delay), app)
            .with_graceful_shutdown(async move { stop.cancelled().await })
            .await
        {
            tracing::error!("app server stopped: {e}");
        }
    });

    let mut background = vec![
        tokio::spawn(watch_heartbeats(Arc::clone(&state))),
        tokio::spawn(lock_api::watch_idle(Arc::clone(&state))),
    ];
    if let Some(rx) = config.embedding {
        background.push(tokio::spawn(hybrid::watch_engine(Arc::clone(&state), rx)));
    }
    if let Some(lib) = state.library.clone() {
        let dir = data.documents();
        let st = Arc::clone(&state);
        background.push(tokio::spawn(async move {
            match tokio::task::spawn_blocking(move || lib.sync_documents(&dir)).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => tracing::warn!("indexing documents failed: {e:#}"),
                Err(e) => tracing::warn!("indexing documents failed: {e}"),
            }
            // New or changed files need vectors (a no-op until the engine is ready).
            hybrid::embed_documents(&st);
        }));
    }

    tracing::info!("app server listening on http://{addr}");
    Ok(RunningServer {
        addr,
        token: config.session_token,
        state,
        serve,
        stop_serving,
        background,
    })
}

/// The app. The loopback and LAN listeners each wrap it with a [`lan::Listener`] layer.
fn router(state: Arc<AppState>) -> Router {
    let upload_limit = api::MAX_UPLOAD_BYTES as usize + 1024 * 1024;
    Router::new()
        .route("/api/status", get(api::status))
        .route("/api/heartbeat", post(api::heartbeat))
        .route("/api/quit", post(api::quit))
        .route("/api/chats", get(api::list_chats).post(api::create_chat))
        .route(
            "/api/chats/{id}",
            patch(api::rename_chat).delete(api::delete_chat),
        )
        .route(
            "/api/chats/{id}/messages",
            get(api::list_messages)
                .post(chat::send)
                .layer(DefaultBodyLimit::max(images::SEND_BODY_LIMIT)),
        )
        .route("/api/chats/{id}/images/{image}", get(api::chat_image))
        .route("/api/chats/{id}/regenerate", post(chat::regenerate))
        .route(
            "/api/settings",
            get(api::get_settings).put(api::put_settings),
        )
        .route("/api/models/switch", post(api::switch_model))
        .route(
            "/api/transcribe",
            post(transcribe::transcribe).layer(DefaultBodyLimit::max(transcribe::BODY_LIMIT)),
        )
        .route("/api/library/search", get(api::search))
        .route("/api/library/articles/{id}", get(api::article))
        .route("/api/library/packs", get(api::packs))
        .route("/api/library/browse", get(browse::browse))
        .route("/api/library/browse/articles", get(browse::articles))
        .route("/api/library/browse/letters", get(browse::letters))
        .route(
            "/api/documents",
            get(api::list_documents)
                .post(api::upload_document)
                .layer(DefaultBodyLimit::max(upload_limit)),
        )
        .route("/api/documents/{id}", delete(api::delete_document))
        .route("/api/notes", get(notes::list).post(notes::create))
        .route(
            "/api/notes/{id}",
            get(notes::get).patch(notes::update).delete(notes::delete),
        )
        .route("/api/lock", get(lock_api::get))
        .route("/api/lock/setup", post(lock_api::setup))
        .route("/api/lock/unlock", post(lock_api::unlock))
        .route("/api/lock/lock", post(lock_api::lock_now))
        .route("/api/lock/change", post(lock_api::change))
        .route("/api/lock/remove", post(lock_api::remove))
        .route(
            "/api/lock/settings",
            axum::routing::put(lock_api::put_settings),
        )
        .route("/api/about", get(api::about))
        .route("/api/maps", get(maps_api::packs))
        .route("/api/maps/places", get(maps_api::places))
        .route("/api/maps/spot", get(maps_api::spot))
        .route("/api/maps/route", get(maps_api::route))
        .route(
            "/api/maps/pins",
            get(maps_api::list_pins).post(maps_api::add_pin),
        )
        .route(
            "/api/maps/pins/{id}",
            patch(maps_api::update_pin).delete(maps_api::delete_pin),
        )
        .route(
            "/api/maps/here",
            axum::routing::put(maps_api::set_here).delete(maps_api::clear_here),
        )
        .route("/maps/{file}", get(maps_api::tile_file))
        .route("/library/files/{pack}/{*path}", get(originals::file))
        .route("/library/original/{id}", get(originals::original))
        .route("/api/lan", get(lan_api::get_lan).put(lan_api::put_lan))
        .route(
            "/api/lan/pairing",
            post(lan_api::new_code).delete(lan_api::cancel_code),
        )
        .route("/api/lan/devices/{id}", delete(lan_api::revoke))
        .route("/api/pair", post(lan_api::pair))
        .route("/api/{*rest}", axum::routing::any(api::not_found))
        .fallback(assets::serve)
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&state),
            auth::guard,
        ))
        // Outermost, so the guard's own refusals get it too.
        .layer(axum::middleware::from_fn(auth::no_store_api))
        .with_state(state)
}

/// Send each write on an accepted connection at once (`TCP_NODELAY`). With Nagle's
/// algorithm on, a map tile response, whose body follows its headers in a second
/// write, waited for the browser's delayed ACK on a kept-alive connection: about
/// 40 ms per tile on Linux (measured with `examples/maps_bench.rs`).
pub(crate) fn no_delay(tcp: &mut tokio::net::TcpStream) {
    if let Err(e) = tcp.set_nodelay(true) {
        tracing::debug!("could not set TCP_NODELAY: {e}");
    }
}

/// Send Quit when the deadline set by the last heartbeat passes (see `api::heartbeat`).
async fn watch_heartbeats(state: Arc<AppState>) {
    let tick =
        (state.heartbeat_timeout / 4).clamp(Duration::from_millis(50), Duration::from_secs(1));
    let mut interval = tokio::time::interval(tick);
    loop {
        interval.tick().await;
        let stale = state
            .heartbeat_deadline
            .lock()
            .ok()
            .and_then(|h| *h)
            .is_some_and(|d| std::time::Instant::now() >= d);
        // A paired phone still in use keeps Prep Stick running.
        if stale && !state.lan.phone_alive(std::time::Instant::now()) {
            tracing::info!("no heartbeat before the deadline; quitting");
            state.send_quit();
            return;
        }
    }
}
