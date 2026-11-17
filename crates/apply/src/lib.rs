//! Applies a Prep Stick update file to a stick (phase U2 of
//! `docs/plans/2026-11-15-stick-updater.md`).
//!
//! 1. **Prepare** ([`prepare`]): open and verify the file, unwrap its content key, read
//!    the whole body once to check its signed hash and read `release.json`, apply the
//!    version rules, and check which files on the stick already match.
//! 2. **Plan** ([`Prepared::plan`]): the files to write and delete, the space case (1 to
//!    4), the filesystem check, and what can be removed to make room.
//! 3. **Run** ([`Prepared::run`]): back up `data/`, extract changed files to
//!    `.update/staging/` checking each SHA-256, write `.update/journal.json`, rename into
//!    place in the commit order, clean up.
//! 4. **Resume** ([`resume`]): a journal left by a stop is finished from the staged files.
//!
//! An empty target volume works too: there is nothing to check or back up, so every
//! file is written (the digital edition's install, W5).
//!
//! The frozen envelope reader is `prepstick-update`; this crate is the new launcher's
//! side of the hand-off and may change in every release, except journal format 1
//! ([`journal::Journal`], `.update/journal.json`), which is frozen: every launcher ever
//! sold reads it to finish a stopped commit. A change needs a higher `format` that keeps
//! `format`, `body_sha256` and `update_file`, and a decision record
//! (`docs/update-file-format.md`, "The update journal";
//! `docs/decisions/2026-11-16-journal-format-frozen.md`).

pub mod backup;
pub mod error;
pub mod hooks;
pub mod install;
pub mod journal;
pub mod plan;
pub mod prepare;
pub mod room;
pub mod run;
pub mod volume;

pub use error::ApplyError;
pub use hooks::{FailPoint, Hooks};
pub use install::{InstallError, Refusal, install};
pub use journal::{Journal, JournalState};
pub use plan::{BackupChoice, Choices, Plan, SpaceCase};
pub use prepare::{Mode, Prepared, prepare};
pub use run::{AddonNotice, Outcome, resume, stick_addons_out_of_date};
pub use volume::{FakeVolume, FsKind, OsVolume, Volume, VolumeInfo};

/// Room kept free after an update: 512 MiB or 1% of the stick, whichever is larger. A
/// full exFAT stick is slow, and the app writes chats after the update.
pub fn margin(total: u64) -> u64 {
    (512 * 1024 * 1024).max(total / 100)
}

/// Room for `.update/` itself (the journal and the generated files).
pub const UPDATE_DIR_BYTES: u64 = 1024 * 1024;

/// Steps shown on the Update screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Reading the whole update file once to check it.
    Verifying,
    /// Checking which files on the stick already match.
    Checking,
    BackingUp,
    Extracting,
    Committing,
    CleaningUp,
    Done,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Verifying => "Checking the update file",
            Self::Checking => "Checking the stick",
            Self::BackingUp => "Backing up your chats and notes",
            Self::Extracting => "Writing new files",
            Self::Committing => "Putting new files in place",
            Self::CleaningUp => "Cleaning up",
            Self::Done => "Done",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Progress {
    pub phase: Phase,
    pub done: u64,
    pub total: u64,
    pub file: Option<String>,
}

impl Progress {
    pub fn new(phase: Phase, done: u64, total: u64) -> Self {
        Self {
            phase,
            done,
            total,
            file: None,
        }
    }
    pub fn file(mut self, f: &str) -> Self {
        self.file = Some(f.to_string());
        self
    }
}

/// Progress callback. Called often; keep it cheap.
pub type ProgressFn = dyn Fn(Progress) + Send + Sync;

/// `4.8 GB`, `512 MB`, `12 KB` (decimal units, as stick sizes are sold).
pub fn fmt_bytes(n: u64) -> String {
    const UNITS: [(&str, u64); 3] = [("GB", 1_000_000_000), ("MB", 1_000_000), ("KB", 1_000)];
    for (u, size) in UNITS {
        if n >= size {
            let v = n as f64 / size as f64;
            return if v >= 10.0 {
                format!("{v:.0} {u}")
            } else {
                format!("{v:.1} {u}")
            };
        }
    }
    format!("{n} bytes")
}

#[cfg(test)]
mod tests {
    #[test]
    fn bytes_read_plainly() {
        assert_eq!(super::fmt_bytes(4_800_000_000), "4.8 GB");
        assert_eq!(super::fmt_bytes(22_870_000_000), "23 GB");
        assert_eq!(super::fmt_bytes(512), "512 bytes");
        assert_eq!(super::margin(64_000_000_000), 640_000_000);
        assert_eq!(super::margin(1 << 30), 512 * 1024 * 1024);
    }
}
