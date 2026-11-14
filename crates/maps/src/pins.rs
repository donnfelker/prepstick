//! Map pins and the manual "I'm here" spot, in `data/pins.json`.
//!
//! Saves go to a temporary file in the same folder, are synced, then renamed over
//! the old file, so a pulled stick leaves either the old or the new file, never half
//! of one.

use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const MAX_PINS: usize = 5000;
pub const MAX_NAME: usize = 200;
pub const MAX_NOTE: usize = 2000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub lat: f64,
    pub lon: f64,
    pub created_at: String,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Here {
    pub lat: f64,
    pub lon: f64,
    pub set_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PinFile {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default)]
    pub pins: Vec<Pin>,
    #[serde(default)]
    pub here: Option<Here>,
}

fn version() -> u32 {
    1
}

/// What a client may set on a pin.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PinInput {
    pub name: Option<String>,
    pub note: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn valid_point(lat: f64, lon: f64) -> bool {
    lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
}

fn clean(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Write `bytes` to a temporary file in the same folder, sync it, then rename it over
/// `path`, so a pulled stick leaves the old file or the new one, never half of one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(
        ".{}.tmp-{}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("pins.json"),
        uuid::Uuid::new_v4().simple()
    ));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)?;
        anyhow::Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

impl PinFile {
    /// Load, or an empty file when it is missing. A damaged file is an error so a
    /// save never silently replaces the user's pins.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self {
                version: 1,
                ..Default::default()
            }),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        write_atomic(path, &serde_json::to_vec_pretty(self)?)
    }

    pub fn add(&mut self, input: PinInput) -> Result<Pin, String> {
        if self.pins.len() >= MAX_PINS {
            return Err(format!("You can save up to {MAX_PINS} pins."));
        }
        let (Some(lat), Some(lon)) = (input.lat, input.lon) else {
            return Err("A pin needs lat and lon.".into());
        };
        if !valid_point(lat, lon) {
            return Err("That spot is not on the map.".into());
        }
        let name = clean(input.name.as_deref().unwrap_or(""), MAX_NAME);
        let pin = Pin {
            id: format!("pin-{}", uuid::Uuid::new_v4().simple()),
            name: if name.is_empty() { "Pin".into() } else { name },
            note: clean(input.note.as_deref().unwrap_or(""), MAX_NOTE),
            lat,
            lon,
            created_at: now(),
            updated_at: None,
        };
        self.pins.push(pin.clone());
        Ok(pin)
    }

    /// `Ok(None)` when there is no pin with that id.
    pub fn update(&mut self, id: &str, input: PinInput) -> Result<Option<Pin>, String> {
        let Some(pin) = self.pins.iter_mut().find(|p| p.id == id) else {
            return Ok(None);
        };
        let lat = input.lat.unwrap_or(pin.lat);
        let lon = input.lon.unwrap_or(pin.lon);
        if !valid_point(lat, lon) {
            return Err("That spot is not on the map.".into());
        }
        if let Some(n) = input.name {
            let n = clean(&n, MAX_NAME);
            pin.name = if n.is_empty() { "Pin".into() } else { n };
        }
        if let Some(n) = input.note {
            pin.note = clean(&n, MAX_NOTE);
        }
        pin.lat = lat;
        pin.lon = lon;
        pin.updated_at = Some(now());
        Ok(Some(pin.clone()))
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.pins.len();
        self.pins.retain(|p| p.id != id);
        self.pins.len() != before
    }

    pub fn set_here(&mut self, lat: f64, lon: f64) -> Result<Here, String> {
        if !valid_point(lat, lon) {
            return Err("That spot is not on the map.".into());
        }
        let here = Here {
            lat,
            lon,
            set_at: now(),
        };
        self.here = Some(here.clone());
        Ok(here)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_update_remove_and_save_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data").join("pins.json");
        let mut f = PinFile::load(&path).unwrap();
        assert!(f.pins.is_empty());
        let p = f
            .add(PinInput {
                name: Some("  Camp\u{0007} ".into()),
                lat: Some(35.6),
                lon: Some(-82.5),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(p.name, "Camp");
        f.set_here(35.5, -82.4).unwrap();
        f.save(&path).unwrap();
        let mut again = PinFile::load(&path).unwrap();
        assert_eq!(again, f);
        let u = again
            .update(
                &p.id,
                PinInput {
                    note: Some("water here".into()),
                    ..Default::default()
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(u.note, "water here");
        assert!(again.update("nope", PinInput::default()).unwrap().is_none());
        assert!(again.remove(&p.id));
        assert!(!again.remove(&p.id));
        again.save(&path).unwrap();
        // No temp files left behind.
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["pins.json".to_string()]);
    }

    #[test]
    fn rejects_bad_points_and_damaged_files() {
        let mut f = PinFile::default();
        assert!(
            f.add(PinInput {
                lat: Some(91.0),
                lon: Some(0.0),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            f.add(PinInput {
                lat: Some(f64::NAN),
                lon: Some(0.0),
                ..Default::default()
            })
            .is_err()
        );
        assert!(f.add(PinInput::default()).is_err());
        assert!(f.set_here(0.0, 181.0).is_err());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pins.json");
        std::fs::write(&path, "{not json").unwrap();
        assert!(PinFile::load(&path).is_err());
    }
}
