//! Errors while applying, each with the sentence the Update screen shows.

use prepstick_common::release::ReleaseError;
use prepstick_update::UpdateError;
use prepstick_update::error::{MSG_DAMAGED, MSG_NEWER_LAUNCHER};

use crate::fmt_bytes;

pub const MSG_RUNNING: &str =
    "Prep Stick is running from this stick. Quit it, then start the update again.";
pub const MSG_NEEDS_FILE: &str = "An update did not finish. Put the update file back in this computer's Downloads folder or on the stick, then start Prep Stick again.";
pub const MSG_IN_PLACE: &str =
    "Prep Stick won't start until this finishes. Keep the update file until it's done.";

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    /// The envelope: damaged, untrusted, no keys, newer format, not for this launcher.
    #[error(transparent)]
    Update(#[from] UpdateError),
    #[error(transparent)]
    Release(#[from] ReleaseError),
    /// A header `kind` added by a later release.
    #[error("update kind {0:?} is newer than this launcher reads")]
    NewerKind(String),
    #[error("the stick ({stick}) is newer than this update ({update})")]
    Older { stick: String, update: String },
    /// Case 4: the release needs a bigger stick.
    #[error("this release needs a stick of at least {min} bytes; this one is {total}")]
    TooSmall { min: u64, total: u64 },
    /// Case 3, when Update is pressed anyway.
    #[error("{missing} more bytes are needed")]
    NoRoom { missing: u64 },
    /// Case 2 without the user's agreement.
    #[error("replacing files one at a time needs the user's agreement")]
    InPlaceNotAgreed,
    /// FAT32 and a required file over 4 GiB.
    #[error("{fs} can't hold {}", components.join(", "))]
    Filesystem { fs: String, components: Vec<String> },
    /// An optional component that can't be stored on this filesystem was not left out.
    #[error("{fs} can't hold {component}; leave it out")]
    MustLeaveOut { fs: String, component: String },
    /// The disk filled up while writing.
    #[error("out of space: {needed} bytes needed, {free} free")]
    OutOfSpace { needed: u64, free: u64 },
    #[error("damaged update: {0}")]
    Damaged(String),
    /// A journal whose staging is incomplete, and no update file to finish from.
    #[error("the unfinished update needs its update file")]
    NeedsFile,
    /// A journal written by a later launcher.
    #[error("the unfinished update's journal is format {0}; this launcher reads 1")]
    NewerJournal(u32),
    #[error("the data backup failed: {0}")]
    Backup(std::io::Error),
    /// A file or folder the release writes is in the way (a folder where a file goes).
    #[error("{0} is in the way")]
    InTheWay(String),
    /// Test hook: a failure injected at a step.
    #[error("injected failure at {0}")]
    Injected(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl ApplyError {
    /// Short code for the Update screen and logs.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Update(e) => e.code(),
            Self::Release(ReleaseError::NewerSchema(_))
            | Self::NewerJournal(_)
            | Self::NewerKind(_) => "needs_newer_launcher",
            Self::Release(_) | Self::Damaged(_) => "damaged",
            Self::Older { .. } => "older",
            Self::TooSmall { .. } => "too_small",
            Self::NoRoom { .. } => "no_room",
            Self::InPlaceNotAgreed => "needs_agreement",
            Self::Filesystem { .. } | Self::MustLeaveOut { .. } => "filesystem",
            Self::OutOfSpace { .. } => "out_of_space",
            Self::NeedsFile => "needs_file",
            Self::Backup(_) => "backup_failed",
            Self::InTheWay(_) => "in_the_way",
            Self::Injected(_) => "injected",
            Self::Io(_) => "io",
        }
    }

    /// True when the user can fix it on the Update screen and press Update again.
    pub fn can_retry(&self) -> bool {
        matches!(
            self,
            Self::NoRoom { .. }
                | Self::OutOfSpace { .. }
                | Self::InPlaceNotAgreed
                | Self::MustLeaveOut { .. }
                | Self::Backup(_)
                | Self::Io(_)
        )
    }

    /// The sentence shown to the user.
    pub fn user_message(&self) -> String {
        match self {
            Self::Update(e) => e.user_message(),
            Self::Release(ReleaseError::NewerSchema(_))
            | Self::NewerJournal(_)
            | Self::NewerKind(_) => MSG_NEWER_LAUNCHER.into(),
            Self::Release(_) | Self::Damaged(_) => MSG_DAMAGED.into(),
            Self::Older { stick, update } => {
                format!("This stick is newer ({stick}) than this update ({update}).")
            }
            Self::TooSmall { min, .. } => format!(
                "This version needs a stick of at least {}. Your stick keeps working as it is.",
                stick_size(*min)
            ),
            Self::NoRoom { missing } => format!(
                "The stick needs {} more free space. Choose what to remove below.",
                fmt_bytes(*missing)
            ),
            Self::InPlaceNotAgreed => format!("{MSG_IN_PLACE} Tick the box to agree."),
            Self::Filesystem { fs, components } => format!(
                "This stick is {fs}, which can't hold files over 4 GB ({}). Reformat it as exFAT, then copy Prep Stick back onto it.",
                components.join(", ")
            ),
            Self::MustLeaveOut { fs, component } => {
                format!("This stick is {fs}, which can't hold {component}. Leave it out.")
            }
            Self::OutOfSpace { needed, free } => format!(
                "The stick ran out of space ({} needed, {} free). What is already done is kept. Make room below, then press Update to go on.",
                fmt_bytes(*needed),
                fmt_bytes(*free)
            ),
            Self::NeedsFile => MSG_NEEDS_FILE.into(),
            Self::Backup(e) => format!("Prep Stick could not back up your chats ({e})."),
            Self::InTheWay(p) => {
                format!("Something on the stick is in the way of the update ({p}).")
            }
            Self::Injected(p) => format!("Stopped at {p} (test)."),
            Self::Io(e) if crate::volume::is_disk_full(e) => {
                "The stick ran out of space. Make room, then press Update to go on.".into()
            }
            Self::Io(e) => format!("Prep Stick could not write to the stick ({e})."),
        }
    }
}

/// Marketed stick size for a byte count: 64 GB, 128 GB, ...
fn stick_size(bytes: u64) -> String {
    let gb = bytes.div_ceil(1_000_000_000);
    let mut size = 8;
    while size < gb {
        size *= 2;
    }
    format!("{size} GB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_follow_the_plan() {
        let e = ApplyError::Older {
            stick: "1.7.0".into(),
            update: "1.5.0".into(),
        };
        assert_eq!(
            e.user_message(),
            "This stick is newer (1.7.0) than this update (1.5.0)."
        );
        let e = ApplyError::TooSmall {
            min: 100_000_000_000,
            total: 64_000_000_000,
        };
        assert_eq!(
            e.user_message(),
            "This version needs a stick of at least 128 GB. Your stick keeps working as it is."
        );
        let e = ApplyError::Release(ReleaseError::NewerSchema(2));
        assert_eq!(e.user_message(), MSG_NEWER_LAUNCHER);
        for e in [
            ApplyError::NeedsFile,
            ApplyError::NoRoom { missing: 5 << 30 },
            ApplyError::Filesystem {
                fs: "FAT32".into(),
                components: vec!["Library".into()],
            },
        ] {
            let m = e.user_message();
            assert!(!m.contains('\u{2014}') && !m.contains('\u{2013}'), "{m}");
        }
    }
}
