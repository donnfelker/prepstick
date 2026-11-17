//! Failure injection, so tests can stop an update at every step as a pulled stick would.
//! A real run uses `Hooks::default()`, which never fails.

use crate::error::ApplyError;

/// Where to stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailPoint {
    /// After the backup, before anything is extracted.
    AfterBackup,
    /// After `n` files were extracted and checked (staged or, in case 2, put in place).
    AfterExtracted(usize),
    /// Everything staged, before the journal is written.
    BeforeJournal,
    /// Before commit step `i` is renamed.
    BeforeStep(usize),
    /// After commit step `i` was renamed, before the journal marks it done.
    AfterRename(usize),
    /// Every step done, before the cleanup.
    Cleanup,
}

#[derive(Debug, Clone, Default)]
pub struct Hooks {
    /// Stop with [`ApplyError::Injected`] when this point is reached.
    pub fail_at: Option<FailPoint>,
    /// Fail writes with "disk full" once this many bytes were staged in this run.
    pub disk_full_after: Option<u64>,
    /// Stop with an I/O error (as a Windows sharing violation would) at this point.
    pub io_error_at: Option<FailPoint>,
}

impl Hooks {
    pub fn fail_at(p: FailPoint) -> Self {
        Self {
            fail_at: Some(p),
            ..Self::default()
        }
    }

    pub fn hit(&self, p: FailPoint) -> Result<(), ApplyError> {
        if self.fail_at == Some(p) {
            return Err(ApplyError::Injected(format!("{p:?}")));
        }
        if self.io_error_at == Some(p) {
            return Err(ApplyError::Io(std::io::Error::other(format!(
                "injected I/O error at {p:?}"
            ))));
        }
        Ok(())
    }
}
