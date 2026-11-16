//! KEYS: the keys this launcher trusts and holds, embedded at build time.
//!
//! - Signing keys (trust): Ed25519 public keys, from `PREPSTICK_SIGNING_PUBKEYS`.
//! - Launcher keys (decryption): 32-byte XChaCha20-Poly1305 keys, from
//!   `PREPSTICK_LAUNCHER_KEYS`. Each unwraps an update file's content key.
//!
//! Both are `id:hex` lists (`src/keyspec.rs`), checked by `build.rs`. Production keys are
//! made and held by Donn (plan D1) and given to release builds only; they are never in git
//! or CI. A build without them (every dev build) has no keys and reports update files as
//! "can't be read by this build". Test keys live in `src/test_keys.rs` only.

use std::fmt;

use ed25519_dalek::VerifyingKey;
use zeroize::Zeroizing;

use crate::keyspec;

/// A launcher key: its id (as listed in an update file's `recipients`) and the key.
pub struct LauncherKey {
    pub id: String,
    key: Zeroizing<[u8; 32]>,
}

impl LauncherKey {
    pub fn new(id: impl Into<String>, key: [u8; 32]) -> Self {
        Self {
            id: id.into(),
            key: Zeroizing::new(key),
        }
    }
    pub(crate) fn bytes(&self) -> &[u8; 32] {
        &self.key
    }
}

impl fmt::Debug for LauncherKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LauncherKey")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// A trusted Ed25519 public key and its id.
#[derive(Debug, Clone)]
pub struct SigningPublicKey {
    pub id: String,
    pub key: VerifyingKey,
}

/// Everything this launcher needs to read update files.
#[derive(Debug, Default)]
pub struct Keys {
    pub signing: Vec<SigningPublicKey>,
    pub launcher: Vec<LauncherKey>,
}

impl Keys {
    /// No signing key or no launcher key: this build cannot read update files.
    pub fn is_empty(&self) -> bool {
        self.signing.is_empty() || self.launcher.is_empty()
    }

    /// Parse the two build-time lists. Refuses test key ids, bad hex, and public keys that
    /// are not valid Ed25519 points.
    pub fn from_lists(signing: &str, launcher: &str) -> Result<Self, String> {
        let signing = keyspec::parse_list(signing)?
            .into_iter()
            .map(|k| {
                VerifyingKey::from_bytes(&k.bytes)
                    .map(|key| SigningPublicKey {
                        id: k.id.clone(),
                        key,
                    })
                    .map_err(|_| format!("signing key {:?} is not a valid Ed25519 key", k.id))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let launcher = keyspec::parse_list(launcher)?
            .into_iter()
            .map(|k| LauncherKey::new(k.id, k.bytes))
            .collect();
        Ok(Self { signing, launcher })
    }

    /// The keys embedded in this binary. Empty in dev builds.
    pub fn embedded() -> Self {
        let signing = option_env!("PREPSTICK_SIGNING_PUBKEYS").unwrap_or("");
        let launcher = option_env!("PREPSTICK_LAUNCHER_KEYS").unwrap_or("");
        match Self::from_lists(signing, launcher) {
            Ok(k) => k,
            Err(e) => {
                // build.rs checks the same lists, so this only happens with an invalid
                // Ed25519 point, which build.rs cannot check.
                tracing::error!(
                    "the embedded update keys are invalid ({e}); update files can't be read"
                );
                Self::default()
            }
        }
    }

    /// True when any key id is a test key id. Release builds never have one.
    pub fn has_test_keys(&self) -> bool {
        self.signing
            .iter()
            .map(|k| &k.id)
            .chain(self.launcher.iter().map(|k| &k.id))
            .any(|id| id.starts_with(keyspec::TEST_KEY_PREFIX))
    }

    pub fn signing_key(&self, id: &str) -> Option<&VerifyingKey> {
        self.signing.iter().find(|k| k.id == id).map(|k| &k.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX_A: &str = "0101010101010101010101010101010101010101010101010101010101010101";

    #[test]
    fn refuses_test_key_ids() {
        let pk = hex::encode(crate::test_keys::signing(1).verifying_key().to_bytes());
        let e = Keys::from_lists(&format!("test-sign-1:{pk}"), "").unwrap_err();
        assert!(e.contains("test key"), "{e}");
        let e = Keys::from_lists("", &format!("test-launcher-1:{HEX_A}")).unwrap_err();
        assert!(e.contains("test key"), "{e}");
        // The same keys under a production-style id are accepted.
        let k = Keys::from_lists(
            &format!("sign-2026a:{pk}"),
            &format!("launch-2026a:{HEX_A}"),
        )
        .unwrap();
        assert!(!k.is_empty());
        assert!(!k.has_test_keys());
    }

    #[test]
    fn refuses_bad_lists() {
        assert!(Keys::from_lists("nocolon", "").is_err());
        assert!(Keys::from_lists("Upper:00", "").is_err());
        assert!(Keys::from_lists("", "a:0101").is_err());
        assert!(Keys::from_lists("", &format!("a:{HEX_A},a:{HEX_A}")).is_err());
        let k = Keys::from_lists(" ", "\n").unwrap();
        assert!(k.is_empty());
    }

    #[test]
    fn this_build_embeds_no_test_keys() {
        // A dev or test build has no keys at all; a release build has only real ones.
        let k = Keys::embedded();
        assert!(!k.has_test_keys());
    }

    #[test]
    fn test_key_ids_are_marked() {
        let k = crate::test_keys::keys(&[1], &[1]);
        assert!(k.has_test_keys());
    }
}
