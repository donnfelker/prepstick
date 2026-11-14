//! Passphrase lock crypto: Argon2id key derivation and XChaCha20-Poly1305 sealing
//! (docs/decisions/2026-11-14-encrypted-chats-and-notes.md).
//!
//! A random data key seals the user's text field by field. The passphrase key (from
//! Argon2id) seals only the data key. Opening the wrapped data key is the passphrase
//! check: a wrong passphrase fails the Poly1305 tag, compared in constant time.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

/// Prefix of every sealed value: format version 1.
pub const PREFIX: &str = "e1:";
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const KEY_LEN: usize = 32;
const SALT_LEN: usize = 16;
/// Associated data for the wrapped data key.
const WRAP_AAD: &[u8] = b"prepstick-lock-v1:data-key";

pub const MIN_PASSPHRASE_CHARS: usize = 8;
pub const MAX_PASSPHRASE_CHARS: usize = 1024;

/// Argon2id parameters, stored with each stick's lock so later changes do not break it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    /// Memory in KiB.
    pub m_kib: u32,
    /// Passes.
    pub t: u32,
    /// Lanes.
    pub p: u32,
}

/// 128 MiB, 3 passes, 1 lane: 140 ms on an Apple M3 Max, about 0.5 to 1 s expected on
/// the 8 GB baseline laptop (see the decision record).
pub const DEFAULT_KDF: KdfParams = KdfParams {
    m_kib: 128 * 1024,
    t: 3,
    p: 1,
};

/// Cheap parameters for tests (debug builds run Argon2 slowly).
pub const TEST_KDF: KdfParams = KdfParams {
    m_kib: 256,
    t: 1,
    p: 1,
};

/// What is stored in the `lock` table (as JSON). Nothing here is secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockMeta {
    pub version: u32,
    pub kdf: KdfParams,
    /// Base64 of 16 random bytes.
    pub salt: String,
    /// The data key sealed with the passphrase key (`e1:` format).
    pub wrapped_key: String,
    /// Lock after this many minutes with no use. 0 means never.
    pub auto_lock_minutes: u32,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum VaultError {
    #[error("That passphrase is not right.")]
    WrongPassphrase,
    #[error("a sealed value is damaged or does not belong here")]
    Damaged,
    #[error("key derivation failed: {0}")]
    Kdf(String),
}

/// The data key. Zeroized on drop (the cipher's key schedule too, through the
/// `zeroize` feature of `chacha20poly1305`).
pub struct DataKey {
    cipher: XChaCha20Poly1305,
}

impl DataKey {
    fn from_bytes(bytes: &[u8; KEY_LEN]) -> Self {
        Self {
            cipher: XChaCha20Poly1305::new_from_slice(bytes).expect("32-byte key"),
        }
    }

    /// Seal `plain`, bound to `aad` (for example `msg:content:<id>`).
    pub fn seal(&self, aad: &str, plain: &[u8]) -> String {
        seal_with(&self.cipher, aad.as_bytes(), plain)
    }

    /// Open a value from [`DataKey::seal`] with the same `aad`.
    pub fn open(&self, aad: &str, sealed: &str) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        open_with(&self.cipher, aad.as_bytes(), sealed)
    }

    /// [`DataKey::open`] for text.
    pub fn open_str(&self, aad: &str, sealed: &str) -> Result<String, VaultError> {
        let bytes = self.open(aad, sealed)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| VaultError::Damaged)
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    rand::fill(&mut b);
    b
}

fn seal_with(cipher: &XChaCha20Poly1305, aad: &[u8], plain: &[u8]) -> String {
    let nonce_bytes: [u8; NONCE_LEN] = random();
    let nonce = XNonce::from(nonce_bytes);
    // Encryption with a valid key and a Vec buffer cannot fail.
    let ct = cipher
        .encrypt(&nonce, Payload { msg: plain, aad })
        .expect("XChaCha20-Poly1305 encryption");
    let mut out = Vec::with_capacity(NONCE_LEN + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    format!("{PREFIX}{}", B64.encode(out))
}

fn open_with(
    cipher: &XChaCha20Poly1305,
    aad: &[u8],
    sealed: &str,
) -> Result<Zeroizing<Vec<u8>>, VaultError> {
    let b64 = sealed.strip_prefix(PREFIX).ok_or(VaultError::Damaged)?;
    let raw = B64.decode(b64).map_err(|_| VaultError::Damaged)?;
    if raw.len() < NONCE_LEN + TAG_LEN {
        return Err(VaultError::Damaged);
    }
    let (n, ct) = raw.split_at(NONCE_LEN);
    let nonce_bytes: [u8; NONCE_LEN] = n.try_into().map_err(|_| VaultError::Damaged)?;
    cipher
        .decrypt(&XNonce::from(nonce_bytes), Payload { msg: ct, aad })
        .map(Zeroizing::new)
        .map_err(|_| VaultError::Damaged)
}

fn passphrase_key(
    passphrase: &str,
    salt: &[u8],
    kdf: KdfParams,
) -> Result<XChaCha20Poly1305, VaultError> {
    let params = Params::new(kdf.m_kib, kdf.t, kdf.p, Some(KEY_LEN))
        .map_err(|e| VaultError::Kdf(e.to_string()))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    let started = std::time::Instant::now();
    argon
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|e| VaultError::Kdf(e.to_string()))?;
    tracing::info!(
        "key derivation took {} ms (Argon2id {} KiB, {} passes)",
        started.elapsed().as_millis(),
        kdf.m_kib,
        kdf.t
    );
    Ok(XChaCha20Poly1305::new_from_slice(key.as_ref()).expect("32-byte key"))
}

/// Check the passphrase's length (in characters).
pub fn check_new_passphrase(passphrase: &str) -> Result<(), String> {
    let n = passphrase.chars().count();
    if n < MIN_PASSPHRASE_CHARS {
        return Err(format!(
            "Use at least {MIN_PASSPHRASE_CHARS} characters. A few words you will remember works well."
        ));
    }
    if n > MAX_PASSPHRASE_CHARS {
        return Err(format!("Use at most {MAX_PASSPHRASE_CHARS} characters."));
    }
    Ok(())
}

/// A new random data key and its metadata, sealed with `passphrase`. Slow (Argon2id).
pub fn create(
    passphrase: &str,
    kdf: KdfParams,
    auto_lock_minutes: u32,
) -> Result<(LockMeta, DataKey), VaultError> {
    let mut key_bytes = Zeroizing::new(random::<KEY_LEN>());
    let meta = wrap(passphrase, kdf, &key_bytes, auto_lock_minutes)?;
    let key = DataKey::from_bytes(&key_bytes);
    key_bytes.zeroize();
    Ok((meta, key))
}

fn wrap(
    passphrase: &str,
    kdf: KdfParams,
    key_bytes: &[u8; KEY_LEN],
    auto_lock_minutes: u32,
) -> Result<LockMeta, VaultError> {
    let salt: [u8; SALT_LEN] = random();
    let pk = passphrase_key(passphrase, &salt, kdf)?;
    Ok(LockMeta {
        version: 1,
        kdf,
        salt: B64.encode(salt),
        wrapped_key: seal_with(&pk, WRAP_AAD, key_bytes),
        auto_lock_minutes,
    })
}

/// Open the data key with `passphrase`. Slow (Argon2id).
pub fn unlock(meta: &LockMeta, passphrase: &str) -> Result<DataKey, VaultError> {
    let bytes = unwrap_bytes(meta, passphrase)?;
    Ok(DataKey::from_bytes(&bytes))
}

fn unwrap_bytes(meta: &LockMeta, passphrase: &str) -> Result<Zeroizing<[u8; KEY_LEN]>, VaultError> {
    let salt = B64.decode(&meta.salt).map_err(|_| VaultError::Damaged)?;
    let pk = passphrase_key(passphrase, &salt, meta.kdf)?;
    let bytes = open_with(&pk, WRAP_AAD, &meta.wrapped_key).map_err(|e| match e {
        VaultError::Damaged => VaultError::WrongPassphrase,
        other => other,
    })?;
    let arr: [u8; KEY_LEN] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| VaultError::Damaged)?;
    Ok(Zeroizing::new(arr))
}

/// Re-wrap the same data key under a new passphrase (new salt). The data is not
/// rewritten. Slow (two Argon2id runs).
pub fn rewrap(
    meta: &LockMeta,
    old: &str,
    new: &str,
    kdf: KdfParams,
) -> Result<(LockMeta, DataKey), VaultError> {
    let bytes = unwrap_bytes(meta, old)?;
    let next = wrap(new, kdf, &bytes, meta.auto_lock_minutes)?;
    Ok((next, DataKey::from_bytes(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_and_bind_to_aad() {
        let (meta, key) = create("correct horse battery", TEST_KDF, 15).unwrap();
        let s = key.seal("msg:content:1", b"boil water one minute");
        assert!(s.starts_with(PREFIX));
        assert!(!s.contains("boil"));
        assert_eq!(
            key.open_str("msg:content:1", &s).unwrap(),
            "boil water one minute"
        );
        // Moved to another row or column: fails.
        assert_eq!(key.open("msg:content:2", &s), Err(VaultError::Damaged));
        // Same text twice: different nonces, different output.
        assert_ne!(s, key.seal("msg:content:1", b"boil water one minute"));
        // Tampered: fails.
        let mut bad = s.clone().into_bytes();
        let i = bad.len() - 3;
        bad[i] = if bad[i] == b'A' { b'B' } else { b'A' };
        assert!(
            key.open("msg:content:1", std::str::from_utf8(&bad).unwrap())
                .is_err()
        );
        assert_eq!(key.open("x", "plain text"), Err(VaultError::Damaged));

        let again = unlock(&meta, "correct horse battery").unwrap();
        assert_eq!(
            again.open_str("msg:content:1", &s).unwrap(),
            "boil water one minute"
        );
    }

    #[test]
    fn wrong_passphrase_and_rewrap() {
        let (meta, key) = create("first passphrase", TEST_KDF, 0).unwrap();
        assert!(matches!(
            unlock(&meta, "first passphrasf"),
            Err(VaultError::WrongPassphrase)
        ));
        let sealed = key.seal("note:body:n", b"cache by the creek");
        let (next, _) = rewrap(&meta, "first passphrase", "second passphrase", TEST_KDF).unwrap();
        assert_ne!(next.salt, meta.salt);
        assert!(matches!(
            unlock(&next, "first passphrase"),
            Err(VaultError::WrongPassphrase)
        ));
        let k2 = unlock(&next, "second passphrase").unwrap();
        assert_eq!(
            k2.open_str("note:body:n", &sealed).unwrap(),
            "cache by the creek"
        );
        assert!(matches!(
            rewrap(&meta, "nope nope nope", "x", TEST_KDF),
            Err(VaultError::WrongPassphrase)
        ));
    }

    #[test]
    fn passphrase_length() {
        assert!(check_new_passphrase("short").is_err());
        assert!(check_new_passphrase("eight ch").is_ok());
        assert!(check_new_passphrase(&"x".repeat(1025)).is_err());
    }
}
