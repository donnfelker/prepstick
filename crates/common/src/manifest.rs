use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::tier::Tier;

/// `models/manifest.json`: the models on the stick and their checksums.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    /// Page the launcher shows when a checksum fails. The app never fetches it.
    pub repair_url: String,
    pub models: Vec<ModelEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelEntry {
    /// Stable id, e.g. "qwen3.5-4b-q4_k_m".
    pub id: String,
    pub display_name: String,
    /// File name inside `models/`.
    pub file: String,
    pub tier: Tier,
    /// Lowercase hex SHA-256 of the file.
    pub sha256: String,
    pub size_bytes: u64,
    /// SPDX id, e.g. "Apache-2.0".
    pub license: String,
    /// Context window to start the engine with.
    pub context_length: u32,
    /// Show the "small model, check the source" notice.
    #[serde(default)]
    pub small_model_notice: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid manifest {path}: {source}")]
    Parse {
        path: String,
        source: serde_json::Error,
    },
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Self, ManifestError> {
        let text = std::fs::read_to_string(path).map_err(|source| ManifestError::Io {
            path: path.display().to_string(),
            source,
        })?;
        serde_json::from_str(&text).map_err(|source| ManifestError::Parse {
            path: path.display().to_string(),
            source,
        })
    }

    pub fn get(&self, id: &str) -> Option<&ModelEntry> {
        self.models.iter().find(|m| m.id == id)
    }

    /// The default model for a host tier: the first model listed at exactly that tier,
    /// falling back to the best model the host can run. `None` for library-only hosts.
    pub fn default_for(&self, host_tier: Tier) -> Option<&ModelEntry> {
        if !host_tier.has_chat_model() {
            return None;
        }
        self.models
            .iter()
            .find(|m| m.tier == host_tier)
            .or_else(|| {
                self.models
                    .iter()
                    .filter(|m| m.tier.has_chat_model() && host_tier.can_run(m.tier))
                    .max_by_key(|m| m.tier)
            })
    }

    /// Models the host can run, for the UI's model switcher.
    pub fn runnable(&self, host_tier: Tier) -> impl Iterator<Item = &ModelEntry> {
        self.models
            .iter()
            .filter(move |m| host_tier.can_run(m.tier))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, tier: Tier) -> ModelEntry {
        ModelEntry {
            id: id.into(),
            display_name: id.into(),
            file: format!("{id}.gguf"),
            tier,
            sha256: String::new(),
            size_bytes: 0,
            license: "Apache-2.0".into(),
            context_length: 8192,
            small_model_notice: false,
        }
    }

    #[test]
    fn default_for_tiers() {
        let m = Manifest {
            version: 1,
            repair_url: String::new(),
            models: vec![entry("small", Tier::Standard), entry("big", Tier::Large)],
        };
        assert_eq!(m.default_for(Tier::Standard).unwrap().id, "small");
        assert_eq!(m.default_for(Tier::Large).unwrap().id, "big");
        assert!(m.default_for(Tier::LibraryOnly).is_none());
        assert_eq!(m.runnable(Tier::Standard).count(), 1);
    }
}
