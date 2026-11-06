//! Local app server (axum). Serves the embedded UI and the API in `docs/api.md`.
//!
//! CONTRACT (owned by the server agent; the launcher builds against these signatures).

use std::net::SocketAddr;
use std::path::PathBuf;

use prepstick_common::{ControlEvent, EngineState, HostInfo, Manifest, StickPaths, Tier};
use tokio::sync::{mpsc, watch};

pub struct AppConfig {
    pub paths: StickPaths,
    /// Usually `paths.data().dir`; a temp folder when the stick is read-only or full.
    pub data_dir: PathBuf,
    /// Shown in the UI when `data_dir` is a temporary profile.
    pub profile_warning: Option<String>,
    /// Random per-session token. Required on every request (see docs/api.md).
    pub session_token: String,
    pub host: HostInfo,
    /// Tier from detected RAM, before any user override.
    pub host_tier: Tier,
    /// `None` when `models/manifest.json` is missing or invalid.
    pub manifest: Option<Manifest>,
    /// Published by the launcher.
    pub engine: watch::Receiver<EngineState>,
    /// Model switches and Quit go back to the launcher.
    pub control: mpsc::Sender<ControlEvent>,
    /// 0 picks a random free port. Always binds 127.0.0.1.
    pub port: u16,
}

pub struct RunningServer {
    pub addr: SocketAddr,
}

impl RunningServer {
    /// `http://127.0.0.1:<port>/?token=<token>`: what the launcher opens in the browser.
    pub fn browser_url(&self) -> String {
        todo!("server agent")
    }
    /// Stop accepting requests, finish in-flight writes, close SQLite cleanly.
    pub async fn shutdown(self) -> anyhow::Result<()> {
        todo!("server agent")
    }
}

/// Bind and start serving in the background. Returns once the socket is bound.
pub async fn start(_config: AppConfig) -> anyhow::Result<RunningServer> {
    todo!("server agent")
}
