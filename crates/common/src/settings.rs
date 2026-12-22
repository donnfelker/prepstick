use std::path::Path;

use serde::{Deserialize, Serialize};

/// User settings, stored as `data/settings.json`. The launcher reads it at start
/// (to pick a model before the server is up); the app server writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Model the user picked. `None` means use the tier default.
    pub model_id: Option<String>,
    /// Copy the model to this computer for faster starts.
    pub cache_model_locally: bool,
    pub theme: Theme,
    /// Check each answer with the answer self-check (judge loop) before it is final.
    /// On by default; the safety eval turns it off to compare.
    pub self_check: bool,
    /// Answer a few high-risk topics with fixed library quotes instead of a model answer
    /// (`docs/decisions/2026-12-18-topic-guard.md`). On by default, no UI control; the
    /// safety eval turns it off to measure the model on those topics.
    pub topic_guard: bool,
    /// Hybrid search (keywords plus meaning) when the stick has an embedding model and
    /// library vectors. Read at launch: the launcher starts the embedding engine only
    /// when this is on. Default [`HYBRID_SEARCH_DEFAULT`].
    pub hybrid_search: bool,
    /// The chat's first-run card about cited answers was dismissed. Off until the
    /// user dismisses it once; older settings files read as off, so it shows once.
    pub citations_card_seen: bool,
}

/// Hybrid search default (see `docs/decisions/2026-11-06-hybrid-search.md`).
pub const HYBRID_SEARCH_DEFAULT: bool = true;

impl Default for Settings {
    fn default() -> Self {
        Self {
            model_id: None,
            cache_model_locally: false,
            theme: Theme::default(),
            self_check: true,
            topic_guard: true,
            hybrid_search: HYBRID_SEARCH_DEFAULT,
            citations_card_seen: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Follows the computer's light or dark setting.
    System,
    Light,
    /// Night: the Field Kit default (docs/design-system.md).
    #[default]
    Dark,
}

impl Settings {
    /// Missing or unreadable settings fall back to defaults.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Write to a temp file then rename, so a yanked stick never leaves half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let s = Settings {
            model_id: Some("x".into()),
            cache_model_locally: true,
            theme: Theme::Dark,
            self_check: false,
            topic_guard: false,
            hybrid_search: true,
            citations_card_seen: true,
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        // Older settings files have no self_check: it is on.
        std::fs::write(&path, r#"{"theme":"dark"}"#).unwrap();
        assert!(Settings::load(&path).self_check);
        // Or no topic_guard: it is on.
        assert!(Settings::load(&path).topic_guard);
        assert_eq!(Settings::load(&path).hybrid_search, HYBRID_SEARCH_DEFAULT);
        // Older settings files have no citations_card_seen: the card shows once.
        assert!(!Settings::load(&path).citations_card_seen);
    }
}
