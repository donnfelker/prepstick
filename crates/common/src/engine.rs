use serde::{Deserialize, Serialize};

/// Which llama-server build to run. Each build lives in its own folder:
/// `bin/<platform>/engine-<slug>/llama-server[.exe]` (see [`crate::paths`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EngineBackend {
    Metal,
    Vulkan,
    Cuda,
    CpuAvx2,
    CpuBaseline,
}

impl EngineBackend {
    pub fn slug(self) -> &'static str {
        match self {
            EngineBackend::Metal => "metal",
            EngineBackend::Vulkan => "vulkan",
            EngineBackend::Cuda => "cuda",
            EngineBackend::CpuAvx2 => "cpu-avx2",
            EngineBackend::CpuBaseline => "cpu-baseline",
        }
    }

    pub fn is_gpu(self) -> bool {
        matches!(
            self,
            EngineBackend::Metal | EngineBackend::Vulkan | EngineBackend::Cuda
        )
    }
}

/// Engine lifecycle, published by the launcher on a `tokio::sync::watch` channel
/// and read by the app server (for proxying and for `/api/status`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EngineState {
    NotStarted,
    /// Host is library-only or the user chose no model.
    NoModel,
    Loading {
        model_id: String,
        /// 0.0 to 1.0 when known.
        progress: Option<f32>,
        message: String,
    },
    Ready {
        model_id: String,
        backend: EngineBackend,
        /// e.g. `http://127.0.0.1:53123`. Always loopback.
        base_url: String,
        /// The engine runs with a vision projector, so chat messages may carry photos.
        #[serde(default)]
        vision: bool,
    },
    Failed {
        message: String,
    },
}

impl EngineState {
    pub fn base_url(&self) -> Option<&str> {
        match self {
            EngineState::Ready { base_url, .. } => Some(base_url),
            _ => None,
        }
    }
}

/// Requests from the app server to the launcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlEvent {
    /// User picked another model in the UI. The launcher restarts the engine with it.
    SwitchModel { model_id: String },
    /// User clicked Quit, or the browser stopped sending heartbeats.
    Quit,
}
