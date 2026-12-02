//! Types shared by the launcher, app server, and library crates.
//!
//! Anything two crates must agree on lives here: where files sit on the stick,
//! the model manifest, host tiers, engine backends, engine state, and settings.

pub mod engine;
pub mod host;
pub mod manifest;
pub mod paths;
pub mod release;
pub mod settings;
pub mod speech;
pub mod stick;
pub mod tier;

pub use engine::{ControlEvent, EngineBackend, EngineState};
pub use host::{CpuFeatures, GpuInfo, HostInfo};
pub use manifest::{EmbeddingEntry, Manifest, ModelEntry, ProjectorEntry, SpeechEntry};
pub use paths::{DataPaths, StickPaths};
pub use release::{Component, Release, ReleaseFile};
pub use settings::{Settings, Theme};
pub use stick::{StickInfo, StickStatus, UpdateFound};
pub use tier::Tier;

/// Product name shown to users.
pub const PRODUCT_NAME: &str = "Prep Stick";
/// Binary and cache-directory name.
pub const BINARY_NAME: &str = "prepstick";
