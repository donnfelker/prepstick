//! TEST ONLY, never ship. Deterministic test keys for the update reader's tests.
//!
//! Every key here is derived from a fixed public seed, so anyone can recompute it. Their
//! ids start with `test-`, which `keyspec::parse_list` (and so `build.rs`) refuses: they
//! can never be embedded in a launcher. This module exists only with `cfg(test)` or the
//! `builder` feature, which the shipped launcher never enables.

use ed25519_dalek::SigningKey;
use sha2::{Digest, Sha256};

use crate::keys::{Keys, LauncherKey, SigningPublicKey};

fn derive(label: &str, n: u32) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"TEST ONLY, never ship: prepstick update ");
    h.update(label.as_bytes());
    h.update(n.to_le_bytes());
    h.finalize().into()
}

/// TEST ONLY: signing key number `n`.
pub fn signing(n: u32) -> SigningKey {
    SigningKey::from_bytes(&derive("signing", n))
}

/// TEST ONLY: id of signing key `n`.
pub fn signing_id(n: u32) -> String {
    format!("test-sign-{n}")
}

/// TEST ONLY: launcher key number `n`.
pub fn launcher(n: u32) -> [u8; 32] {
    derive("launcher", n)
}

/// TEST ONLY: id of launcher key `n`.
pub fn launcher_id(n: u32) -> String {
    format!("test-launcher-{n}")
}

/// TEST ONLY: a launcher that trusts signing keys `signing_ns` and holds launcher keys
/// `launcher_ns`. Built directly, skipping the `test-` refusal in `Keys::from_lists`.
pub fn keys(signing_ns: &[u32], launcher_ns: &[u32]) -> Keys {
    Keys {
        signing: signing_ns
            .iter()
            .map(|&n| SigningPublicKey {
                id: signing_id(n),
                key: signing(n).verifying_key(),
            })
            .collect(),
        launcher: launcher_ns
            .iter()
            .map(|&n| LauncherKey::new(launcher_id(n), launcher(n)))
            .collect(),
    }
}
