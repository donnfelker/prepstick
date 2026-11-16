//! Finding update files at start: the stick root, `updates/`, and the computer's
//! Downloads folder. Only headers are read (a few KB per file); nothing is moved.

use std::path::{Path, PathBuf};

use crate::error::UpdateError;
use crate::format::{EXTENSION, Header, Kind, UpdateFile};
use crate::keys::Keys;
use crate::version::{Relation, Version, relation};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Location {
    /// The stick's root folder.
    Stick,
    /// `<stick>/updates/`.
    StickUpdates,
    /// The computer's Downloads folder (read only, never moved).
    Downloads,
}

impl Location {
    pub fn as_str(self) -> &'static str {
        match self {
            Location::Stick => "stick",
            Location::StickUpdates => "stick_updates",
            Location::Downloads => "downloads",
        }
    }
}

/// What the launcher would do with a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// A full file newer than the stick.
    Update,
    /// A full file with the stick's own version.
    Repair,
    /// An add-on file (checked against `release.json` when applied, in U2).
    Addon,
    /// Not offered; `UpdateError` says why.
    Refused(String, String),
}

impl Action {
    fn refused(e: &UpdateError) -> Self {
        Action::Refused(e.code().to_string(), e.user_message())
    }
    pub fn code(&self) -> &str {
        match self {
            Action::Update => "update",
            Action::Repair => "repair",
            Action::Addon => "addon",
            Action::Refused(code, _) => code,
        }
    }
    pub fn message(&self) -> Option<&str> {
        match self {
            Action::Refused(_, m) => Some(m),
            _ => None,
        }
    }
}

/// One `*.prepstick-update` file.
#[derive(Debug, Clone)]
pub struct Found {
    pub path: PathBuf,
    pub location: Location,
    /// `None` when the header could not be read.
    pub header: Option<Header>,
    pub action: Action,
}

impl Found {
    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
    fn version(&self) -> Option<Version> {
        self.header.as_ref().and_then(|h| h.version.parse().ok())
    }
}

/// Everything found, and what to offer.
#[derive(Debug, Clone, Default)]
pub struct Scan {
    /// Every file, in search order.
    pub found: Vec<Found>,
    /// Index into `found`: the newest full file offered as Update or Repair.
    pub full: Option<usize>,
    /// Indexes into `found`: the newest add-on per component set.
    pub addons: Vec<usize>,
}

impl Scan {
    pub fn full(&self) -> Option<&Found> {
        self.full.map(|i| &self.found[i])
    }
}

/// `*.prepstick-update` files directly in `dir`, by name. Skips macOS `._` files and
/// anything that is not a regular file.
pub fn list_update_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let suffix = format!(".{EXTENSION}");
    let mut out: Vec<PathBuf> = rd
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            name.ends_with(&suffix)
                && !name.starts_with("._")
                && e.file_type().is_ok_and(|t| t.is_file())
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// Read one file's header and decide what to do with it. Checks the signature and that
/// this launcher holds a key for it, so a file that can't be opened is never offered.
pub fn classify(path: &Path, location: Location, stick: &Version, keys: &Keys) -> Found {
    let opened = UpdateFile::open(path);
    let mut found = Found {
        path: path.to_path_buf(),
        location,
        header: opened.as_ref().ok().map(|f| f.header.clone()),
        action: Action::Addon,
    };
    let checked = opened
        .and_then(|f| f.verify(keys))
        .and_then(|v| v.unwrap_key(keys).map(|_| v));
    found.action = match checked {
        Err(e) => Action::refused(&e),
        Ok(v) => match v.header().kind {
            Kind::Addon => Action::Addon,
            // A kind added by a later release: same remedy as a newer format.
            Kind::Unknown => Action::Refused(
                "needs_newer_launcher".into(),
                crate::error::MSG_NEWER_LAUNCHER.into(),
            ),
            Kind::Full => {
                let update = v.file.version();
                match relation(stick, &update) {
                    Relation::Newer => Action::Update,
                    Relation::Same => Action::Repair,
                    Relation::Older => Action::refused(&UpdateError::Older {
                        stick: stick.to_string(),
                        update: update.to_string(),
                    }),
                }
            }
        },
    };
    found
}

/// Look in the stick root, `<stick>/updates/` and `downloads` (in that order), and pick
/// the newest full file to offer plus the newest add-on per component set. Ties keep
/// the first found.
pub fn find_updates(
    stick_root: &Path,
    downloads: Option<&Path>,
    stick: &Version,
    keys: &Keys,
) -> Scan {
    let mut places = vec![
        (stick_root.to_path_buf(), Location::Stick),
        (stick_root.join("updates"), Location::StickUpdates),
    ];
    if let Some(d) = downloads {
        places.push((d.to_path_buf(), Location::Downloads));
    }
    let mut scan = Scan::default();
    for (dir, location) in places {
        for path in list_update_files(&dir) {
            scan.found.push(classify(&path, location, stick, keys));
        }
    }
    for (i, f) in scan.found.iter().enumerate() {
        match f.action {
            Action::Update | Action::Repair => {
                let better = scan
                    .full
                    .is_none_or(|j| f.version() > scan.found[j].version());
                if better {
                    scan.full = Some(i);
                }
            }
            Action::Addon => {
                let comps = f.header.as_ref().map(|h| h.components.clone());
                match scan
                    .addons
                    .iter()
                    .position(|&j| scan.found[j].header.as_ref().map(|h| h.components.clone()) == comps)
                {
                    Some(k) if f.version() > scan.found[scan.addons[k]].version() => {
                        scan.addons[k] = i;
                    }
                    Some(_) => {}
                    None => scan.addons.push(i),
                }
            }
            Action::Refused(..) => {}
        }
    }
    scan
}
