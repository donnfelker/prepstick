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
    /// The embedding model for hybrid search. `None`: keyword search only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding: Option<EmbeddingEntry>,
    /// The speech model for voice input (whisper.cpp `whisper-server`). `None`: no
    /// voice input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech: Option<SpeechEntry>,
}

/// The speech-to-text model the launcher runs on first use of voice input
/// (`docs/decisions/2026-11-14-speech-engine.md`). Checked like a model file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpeechEntry {
    /// Stable id, e.g. "whisper-base.en".
    pub id: String,
    /// File name inside `models/` (a whisper.cpp ggml `.bin`).
    pub file: String,
    /// Lowercase hex SHA-256 of the file.
    pub sha256: String,
    pub size_bytes: u64,
    /// SPDX id, e.g. "MIT".
    pub license: String,
    /// Spoken language passed to the engine, e.g. "en".
    pub language: String,
}

impl SpeechEntry {
    /// As a `ModelEntry`, for the launcher's file check.
    pub fn as_model_entry(&self) -> ModelEntry {
        ModelEntry {
            id: self.id.clone(),
            display_name: self.id.clone(),
            file: self.file.clone(),
            tier: Tier::LibraryOnly,
            sha256: self.sha256.clone(),
            size_bytes: self.size_bytes,
            license: self.license.clone(),
            context_length: 0,
            small_model_notice: false,
            mmproj: None,
        }
    }
}

/// The small embedding model the launcher runs beside the chat model for hybrid
/// search (`library/index/vectors.bin` must have been made with the same file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingEntry {
    /// Stable id, e.g. "bge-small-en-v1.5-q8_0".
    pub id: String,
    /// File name inside `models/`.
    pub file: String,
    /// Lowercase hex SHA-256 of the file.
    pub sha256: String,
    pub size_bytes: u64,
    /// SPDX id, e.g. "MIT".
    pub license: String,
    /// Tokens per input (the engine's context). Longer inputs are cut.
    pub context_length: u32,
}

impl EmbeddingEntry {
    /// As a `ModelEntry`, for the launcher's file check and engine supervisor.
    pub fn as_model_entry(&self) -> ModelEntry {
        ModelEntry {
            id: self.id.clone(),
            display_name: self.id.clone(),
            file: self.file.clone(),
            tier: Tier::LibraryOnly,
            sha256: self.sha256.clone(),
            size_bytes: self.size_bytes,
            license: self.license.clone(),
            context_length: self.context_length,
            small_model_notice: false,
            mmproj: None,
        }
    }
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
    /// The vision projector for this model (`--mmproj`). `None`: no photo reading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mmproj: Option<ProjectorEntry>,
}

/// A multimodal projector GGUF that lets the chat model read photos. Checked like a
/// model file; a missing or bad projector only turns photos off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectorEntry {
    /// File name inside `models/`.
    pub file: String,
    /// Lowercase hex SHA-256 of the file.
    pub sha256: String,
    pub size_bytes: u64,
    /// SPDX id, e.g. "Apache-2.0".
    pub license: String,
}

impl ProjectorEntry {
    /// As a `ModelEntry` for the launcher's file check. It keeps the chat model's id so
    /// the progress shown while it is checked belongs to that model.
    pub fn as_model_entry(&self, model_id: &str) -> ModelEntry {
        ModelEntry {
            id: model_id.to_string(),
            display_name: format!("{model_id} vision projector"),
            file: self.file.clone(),
            tier: Tier::LibraryOnly,
            sha256: self.sha256.clone(),
            size_bytes: self.size_bytes,
            license: self.license.clone(),
            context_length: 0,
            small_model_notice: false,
            mmproj: None,
        }
    }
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
            mmproj: None,
        }
    }

    #[test]
    fn default_for_tiers() {
        let m = Manifest {
            version: 1,
            repair_url: String::new(),
            models: vec![entry("small", Tier::Standard), entry("big", Tier::Large)],
            embedding: None,
            speech: None,
        };
        assert_eq!(m.default_for(Tier::Standard).unwrap().id, "small");
        assert_eq!(m.default_for(Tier::Large).unwrap().id, "big");
        assert!(m.default_for(Tier::LibraryOnly).is_none());
        assert_eq!(m.runnable(Tier::Standard).count(), 1);
    }

    #[test]
    fn projector_is_optional_and_round_trips() {
        let plain: ModelEntry = serde_json::from_str(
            r#"{"id":"m","display_name":"M","file":"m.gguf","tier":"standard","sha256":"ab","size_bytes":1,"license":"Apache-2.0","context_length":8192}"#,
        )
        .unwrap();
        assert!(plain.mmproj.is_none());
        assert!(!serde_json::to_string(&plain).unwrap().contains("mmproj"));
        let with: ModelEntry = serde_json::from_str(
            r#"{"id":"m","display_name":"M","file":"m.gguf","tier":"standard","sha256":"ab","size_bytes":1,"license":"Apache-2.0","context_length":8192,"mmproj":{"file":"p.gguf","sha256":"cd","size_bytes":2,"license":"Apache-2.0"}}"#,
        )
        .unwrap();
        let p = with.mmproj.clone().unwrap();
        assert_eq!(p.file, "p.gguf");
        let e = p.as_model_entry(&with.id);
        assert_eq!(
            (e.id.as_str(), e.size_bytes, e.sha256.as_str()),
            ("m", 2, "cd")
        );
    }

    #[test]
    fn embedding_entry_is_optional() {
        let without: Manifest =
            serde_json::from_str(r#"{"version":1,"repair_url":"","models":[]}"#).unwrap();
        assert!(without.embedding.is_none());
        let with: Manifest = serde_json::from_str(
            r#"{"version":1,"repair_url":"","models":[],"embedding":{"id":"e","file":"e.gguf","sha256":"ab","size_bytes":3,"license":"MIT","context_length":512}}"#,
        )
        .unwrap();
        let e = with.embedding.unwrap();
        assert_eq!(e.as_model_entry().file, "e.gguf");
        assert_eq!(e.as_model_entry().context_length, 512);
    }

    #[test]
    fn speech_entry_is_optional() {
        let without: Manifest =
            serde_json::from_str(r#"{"version":1,"repair_url":"","models":[]}"#).unwrap();
        assert!(without.speech.is_none());
        assert!(!serde_json::to_string(&without).unwrap().contains("speech"));
        let with: Manifest = serde_json::from_str(
            r#"{"version":1,"repair_url":"","models":[],"speech":{"id":"whisper-base.en","file":"ggml-base.en.bin","sha256":"ab","size_bytes":7,"license":"MIT","language":"en"}}"#,
        )
        .unwrap();
        let s = with.speech.unwrap();
        assert_eq!(s.language, "en");
        let e = s.as_model_entry();
        assert_eq!((e.file.as_str(), e.size_bytes), ("ggml-base.en.bin", 7));
    }
}
