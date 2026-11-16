//! Errors, with the sentence each one shows the user (docs/plans/2026-11-15-stick-updater.md).

/// "This file isn't a Prep Stick update, or it's damaged. Download it again."
pub const MSG_DAMAGED: &str =
    "This file isn't a Prep Stick update, or it's damaged. Download it again.";
pub const MSG_NEWER_LAUNCHER: &str = "This update needs a newer Prep Stick launcher. Download the bridge update from the download page.";
pub const MSG_NO_KEYS: &str = "This Prep Stick build can't read update files.";
pub const MSG_NOT_FOR_THIS_LAUNCHER: &str =
    "This Prep Stick can't open this update. Download the bridge update from the download page.";
pub const MSG_NO_LAUNCHER: &str = "This update has no Prep Stick launcher for this computer.";

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    /// No `PSUPDATE` magic: some other file with the extension.
    #[error("not a Prep Stick update file (no PSUPDATE magic)")]
    NotAnUpdate,
    /// Bad layout, bad header, a chunk that fails its check, a body hash mismatch.
    #[error("damaged update file: {0}")]
    Damaged(String),
    /// A format version this launcher does not read.
    #[error("update file format {0} is newer than this launcher reads (1)")]
    NewerFormat(u16),
    /// No signature from a trusted key verifies.
    #[error("no trusted signature verifies")]
    UntrustedSignature,
    /// This build has no update keys (a dev build).
    #[error("this build has no update keys")]
    NoKeys,
    /// No recipient entry for any of this launcher's keys.
    #[error("no recipient entry for this launcher's keys")]
    NotForThisLauncher,
    /// The file has no launcher entry for this OS and CPU.
    #[error("no launcher for {0} in this update file")]
    NoLauncherForPlatform(String),
    /// The update is older than the stick.
    #[error("the stick ({stick}) is newer than this update ({update})")]
    Older { stick: String, update: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl UpdateError {
    /// Short machine code, used as `action` in `/api/status` `updates_found`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotAnUpdate | Self::Damaged(_) | Self::UntrustedSignature => "damaged",
            Self::NewerFormat(_) => "needs_newer_launcher",
            Self::NoKeys => "no_keys",
            Self::NotForThisLauncher => "not_for_this_launcher",
            Self::NoLauncherForPlatform(_) => "no_launcher_for_platform",
            Self::Older { .. } => "older",
            Self::Io(_) => "unreadable",
        }
    }

    /// The sentence shown to the user.
    pub fn user_message(&self) -> String {
        match self {
            Self::NotAnUpdate | Self::Damaged(_) | Self::UntrustedSignature => MSG_DAMAGED.into(),
            Self::NewerFormat(_) => MSG_NEWER_LAUNCHER.into(),
            Self::NoKeys => MSG_NO_KEYS.into(),
            Self::NotForThisLauncher => MSG_NOT_FOR_THIS_LAUNCHER.into(),
            Self::NoLauncherForPlatform(_) => MSG_NO_LAUNCHER.into(),
            Self::Older { stick, update } => {
                format!("This stick is newer ({stick}) than this update ({update}).")
            }
            Self::Io(e) => format!("Prep Stick could not read this file ({e})."),
        }
    }

    pub(crate) fn damaged(why: impl Into<String>) -> Self {
        Self::Damaged(why.into())
    }

    /// Get an `UpdateError` back out of the `io::Error` a [`crate::BodyReader`] returns
    /// through `Read`. Other I/O errors stay `Io`.
    pub fn from_io(e: std::io::Error) -> Self {
        if e.get_ref().is_some_and(|inner| inner.is::<UpdateError>()) {
            match e.into_inner().map(|b| b.downcast::<UpdateError>()) {
                Some(Ok(inner)) => *inner,
                _ => Self::damaged("read error"),
            }
        } else {
            Self::Io(e)
        }
    }
}
