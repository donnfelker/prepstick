//! The stick's own version: the `VERSION` file at the stick root, written by
//! `scripts/make-stick.sh`, and what the launcher found in update files at start.
//!
//! `VERSION` is two lines: the stick version (semver, e.g. `1.0.0`) and the build date
//! (`YYYY-MM-DD`, UTC). See `docs/decisions/2026-11-15-stick-version-file.md`.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Version and build date of this stick, for `/api/status` and the stale-stick notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickInfo {
    /// Semver, e.g. `1.0.0`.
    pub version: String,
    /// Build date `YYYY-MM-DD`, or `None` when neither the stick nor the binary has one.
    pub built: Option<String>,
    /// `stick` when read from `VERSION`, `binary` when it fell back to the launcher's own.
    pub source: String,
}

impl Default for StickInfo {
    fn default() -> Self {
        Self {
            version: "0.0.0".into(),
            built: None,
            source: "binary".into(),
        }
    }
}

/// Is `s` a `YYYY-MM-DD` date with a plausible month and day?
pub fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if !(digits(0..4) && digits(5..7) && digits(8..10)) {
        return false;
    }
    let month: u32 = s[5..7].parse().unwrap_or(0);
    let day: u32 = s[8..10].parse().unwrap_or(0);
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

impl StickInfo {
    /// Parse the text of a `VERSION` file. Line 1 is the version, line 2 (optional) the
    /// build date. Blank lines and surrounding spaces are ignored. `None` when line 1 is
    /// empty or has spaces in it.
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let version = lines.next()?;
        if version.chars().any(char::is_whitespace) || version.len() > 64 {
            return None;
        }
        let built = lines.next().filter(|d| is_iso_date(d)).map(str::to_string);
        Some(Self {
            version: version.to_string(),
            built,
            source: "stick".into(),
        })
    }

    /// Read `<stick>/VERSION`. When it is missing or unreadable (a dev run), use the
    /// launcher's own version and build date. A `VERSION` without a date also takes the
    /// binary's date.
    pub fn load(version_file: &Path, binary_version: &str, binary_built: Option<&str>) -> Self {
        let binary_built = binary_built.filter(|d| is_iso_date(d)).map(str::to_string);
        match std::fs::read_to_string(version_file)
            .ok()
            .and_then(|t| Self::parse(&t))
        {
            Some(mut info) => {
                if info.built.is_none() {
                    info.built = binary_built;
                }
                info
            }
            None => Self {
                version: binary_version.to_string(),
                built: binary_built,
                source: "binary".into(),
            },
        }
    }
}

/// One update file the launcher found at start (`updates_found` in `/api/status`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateFound {
    /// File name only (no folder: the Downloads path holds the user's name).
    pub file: String,
    /// `stick`, `stick_updates` or `downloads`.
    pub location: String,
    /// From the header; `None` when the header could not be read.
    pub version: Option<String>,
    pub released: Option<String>,
    /// `full` or `addon`; `None` when unreadable.
    pub kind: Option<String>,
    /// `update`, `repair`, `addon`, `older`, `needs_newer_launcher`, `damaged`,
    /// `not_for_this_launcher`, `no_keys` or `unreadable`.
    pub action: String,
    /// The sentence to show, for every action but `update`, `repair` and `addon`.
    pub message: Option<String>,
}

/// What the launcher tells the app server about this stick.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StickStatus {
    pub info: StickInfo,
    pub updates_found: Vec<UpdateFound>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_two_lines() {
        let i = StickInfo::parse("1.0.0\n2026-11-15\n").unwrap();
        assert_eq!(i.version, "1.0.0");
        assert_eq!(i.built.as_deref(), Some("2026-11-15"));
        assert_eq!(i.source, "stick");
    }

    #[test]
    fn tolerates_crlf_and_missing_date() {
        let i = StickInfo::parse("  1.2.3\r\n\r\n").unwrap();
        assert_eq!(i.version, "1.2.3");
        assert_eq!(i.built, None);
        let i = StickInfo::parse("1.2.3\nnot a date\n").unwrap();
        assert_eq!(i.built, None);
        assert!(StickInfo::parse("").is_none());
        assert!(StickInfo::parse("1.0 beta\n").is_none());
    }

    #[test]
    fn iso_dates() {
        assert!(is_iso_date("2026-11-15"));
        assert!(!is_iso_date("2026-13-01"));
        assert!(!is_iso_date("2026-1-15"));
        assert!(!is_iso_date("26-11-15xx"));
    }

    #[test]
    fn load_falls_back_to_binary() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("VERSION");
        let i = StickInfo::load(&f, "0.1.0", Some("2026-11-01"));
        assert_eq!(i.version, "0.1.0");
        assert_eq!(i.built.as_deref(), Some("2026-11-01"));
        assert_eq!(i.source, "binary");

        std::fs::write(&f, "1.0.0\n").unwrap();
        let i = StickInfo::load(&f, "0.1.0", Some("2026-11-01"));
        assert_eq!(i.version, "1.0.0");
        assert_eq!(i.built.as_deref(), Some("2026-11-01"));
        assert_eq!(i.source, "stick");

        std::fs::write(&f, "1.0.0\n2026-11-15\n").unwrap();
        let i = StickInfo::load(&f, "0.1.0", Some("2026-11-01"));
        assert_eq!(i.built.as_deref(), Some("2026-11-15"));
    }
}
