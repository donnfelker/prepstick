use std::path::Path;

use serde::{Deserialize, Serialize};

/// User settings, stored as `data/settings.json`. The launcher reads it at start
/// (to pick a model before the server is up); the app server writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Model the user picked. `None` means use the tier default.
    pub model_id: Option<String>,
    /// Copy the model to this computer for faster starts.
    pub cache_model_locally: bool,
    pub theme: Theme,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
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
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
    }
}
