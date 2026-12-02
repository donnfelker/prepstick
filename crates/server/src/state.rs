//! Shared server state.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use prepstick_common::{
    ControlEvent, DataPaths, EngineState, HostInfo, Manifest, ModelEntry, Settings, StickPaths,
    Tier,
};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::db::Db;
use crate::library_backend::LibraryBackend;

pub struct AppState {
    pub token: String,
    pub port: u16,
    pub paths: StickPaths,
    pub data: DataPaths,
    pub profile_warning: Option<String>,
    pub stick: prepstick_common::StickStatus,
    pub host: HostInfo,
    pub host_tier: Tier,
    pub manifest: Option<Manifest>,
    pub engine: watch::Receiver<EngineState>,
    pub control: mpsc::Sender<ControlEvent>,
    /// Voice input (`transcribe`); `None` when there is no speech engine.
    pub speech: Option<Arc<dyn prepstick_common::speech::SpeechService>>,
    pub db: Arc<Db>,
    pub settings: Mutex<Settings>,
    pub library: Option<Arc<dyn LibraryBackend>>,
    pub library_error: Option<String>,
    /// Danger list for the answer self-check (empty when the stick has none).
    pub hazards: Arc<prepstick_library::hazards::HazardList>,
    /// `None` when `maps/` could not be read (a missing folder is an empty `Maps`).
    pub maps: Option<Arc<prepstick_maps::Maps>>,
    pub maps_error: Option<String>,
    pub http: reqwest::Client,
    /// Cancelled on shutdown; every chat stream holds a child token.
    pub shutdown: CancellationToken,
    /// Chat pipelines, so shutdown can wait for their final writes.
    pub tasks: TaskTracker,
    /// Quit after this instant. `None` until the first heartbeat.
    pub heartbeat_deadline: Mutex<Option<Instant>>,
    pub heartbeat_timeout: Duration,
    pub hidden_heartbeat_timeout: Duration,
    pub quit_sent: AtomicBool,
    /// One document upload or delete at a time.
    pub documents_lock: tokio::sync::Mutex<()>,
    /// A background run embedding user documents is going (see `hybrid`).
    pub embed_docs_running: AtomicBool,
    /// Run it once more when it finishes.
    pub embed_docs_again: AtomicBool,
    /// Phone access over Wi-Fi (off at every launch).
    pub lan: crate::lan::Lan,
    /// Last request that counts as use, for the auto-lock (see `lock_api`).
    pub last_activity: Mutex<Instant>,
    /// One passphrase operation at a time (each runs Argon2id with 128 MiB).
    pub lock_ops: tokio::sync::Mutex<()>,
    /// Argon2id parameters for a new or changed passphrase.
    pub lock_kdf: crate::vault::KdfParams,
    /// How long "one minute" of auto-lock is (tests shorten it).
    pub auto_lock_minute: Duration,
}

impl AppState {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Send Quit to the launcher once.
    pub fn send_quit(&self) {
        if !self.quit_sent.swap(true, Ordering::SeqCst) {
            let tx = self.control.clone();
            tokio::spawn(async move {
                let _ = tx.send(ControlEvent::Quit).await;
            });
        }
    }

    /// The model the engine is running or about to run.
    pub fn active_model(&self) -> Option<&ModelEntry> {
        let manifest = self.manifest.as_ref()?;
        let engine_model = match &*self.engine.borrow() {
            EngineState::Ready { model_id, .. } | EngineState::Loading { model_id, .. } => {
                Some(model_id.clone())
            }
            _ => None,
        };
        engine_model
            .or_else(|| self.settings().model_id)
            .and_then(|id| manifest.get(&id))
            .filter(|m| self.host_tier.can_run(m.tier))
            .or_else(|| manifest.default_for(self.host_tier))
    }

    /// A model the user may switch to on this host.
    pub fn runnable_model(&self, id: &str) -> Option<&ModelEntry> {
        self.manifest
            .as_ref()?
            .get(id)
            .filter(|m| m.tier.has_chat_model() && self.host_tier.can_run(m.tier))
    }
}
