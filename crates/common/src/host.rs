use serde::{Deserialize, Serialize};

/// What the launcher detected about the host. Detection lives in the launcher;
/// the app server reports this to the UI.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HostInfo {
    /// "windows", "macos", or "linux".
    pub os: String,
    /// "x86_64" or "aarch64".
    pub arch: String,
    pub os_version: Option<String>,
    pub cpu_brand: String,
    pub cpu_features: CpuFeatures,
    pub total_ram_bytes: u64,
    /// True on Apple Silicon, where the GPU shares system RAM.
    pub unified_memory: bool,
    pub gpus: Vec<GpuInfo>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuFeatures {
    pub avx2: bool,
    pub neon: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuInfo {
    pub name: String,
    /// "nvidia", "amd", "intel", "apple", or "unknown".
    pub vendor: String,
    pub vram_bytes: Option<u64>,
}
