//! Voice input: the contract between the app server (which takes the upload and turns
//! it into 16 kHz WAV) and the launcher (which runs the speech engine on demand).

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};

/// Sample rate of the WAV handed to [`SpeechService::transcribe`].
pub const SPEECH_SAMPLE_RATE: u32 = 16_000;

/// The speech engine's lifecycle, for `/api/status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SpeechState {
    /// Not running (never used yet, or stopped after a while without use).
    Stopped,
    Starting,
    Ready,
    /// The last start failed. The next request tries again.
    Failed {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SpeechError {
    /// The engine could not be started (missing or damaged file, no build that runs).
    #[error("{0}")]
    Unavailable(String),
    /// The engine ran but gave no text (it stopped, or its answer was not readable).
    #[error("{0}")]
    Failed(String),
    /// Prep Stick is shutting down.
    #[error("Prep Stick is stopping.")]
    ShuttingDown,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Runs speech to text. The launcher's implementation starts the engine on first use
/// and stops it after a while without use (`docs/decisions/2026-11-14-speech-on-demand.md`).
pub trait SpeechService: Send + Sync + 'static {
    fn state(&self) -> SpeechState;
    /// `wav` is a 16 kHz mono 16-bit PCM WAV file. Returns the engine's text, as is.
    fn transcribe(&self, wav: Vec<u8>) -> BoxFuture<'_, Result<String, SpeechError>>;
}
