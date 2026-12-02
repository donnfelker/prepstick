//! Reads Prep Stick update files (`*.prepstick-update`).
//!
//! This crate is the part of the launcher that never changes: every launcher ever sold
//! must open update files built years later. It reads the envelope (format 1, see
//! `docs/update-file-format.md`), checks the Ed25519 signatures, unwraps the content key,
//! streams and checks the encrypted body, finds update files at start, and hands off to
//! the new launcher inside the file. Applying an update is the new launcher's job
//! (`--apply`, phase U2).
//!
//! Frozen: a change to the envelope needs a new format version, read alongside format 1,
//! and a decision record. No network, no TLS.

pub mod error;
pub mod format;
pub mod handoff;
pub mod keys;
pub mod keyspec;
pub mod reader;
pub mod scan;
pub mod version;

#[cfg(any(test, feature = "builder"))]
pub mod builder;
#[cfg(any(test, feature = "builder"))]
pub mod test_keys;

#[cfg(test)]
mod tests;

pub use error::UpdateError;
pub use format::{ContentKey, Header, Kind, UpdateFile, VerifiedUpdate};
pub use handoff::{HandOff, hand_off, this_platform};
pub use keys::Keys;
pub use reader::BodyReader;
pub use scan::{Action, Found, Location, Scan, find_updates};
pub use version::{Relation, Version};
