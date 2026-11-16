//! The text form of key lists embedded at build time. Shared with `build.rs`, so it
//! uses only `std`.
//!
//! A list is entries separated by commas or whitespace. Each entry is `<id>:<hex>`, where
//! `<id>` is 1 to 64 characters from `a-z 0-9 - _ .` and `<hex>` is 64 hex digits
//! (32 bytes). Ids starting with `test-` are refused: those are the test keys in
//! `src/test_keys.rs`, which must never ship.

/// Key ids of test keys start with this. A release build refuses them.
pub const TEST_KEY_PREFIX: &str = "test-";

/// Env var with the trusted Ed25519 public keys (`id:hex32`), read at build time.
pub const SIGNING_ENV: &str = "PREPSTICK_SIGNING_PUBKEYS";
/// Env var with the launcher keys (`id:hex32`, XChaCha20-Poly1305 keys), read at build time.
pub const LAUNCHER_ENV: &str = "PREPSTICK_LAUNCHER_KEYS";
/// Set to `1` to make the build fail when either key list is missing (release builds).
pub const REQUIRE_ENV: &str = "PREPSTICK_REQUIRE_UPDATE_KEYS";

pub const MAX_KEY_ID_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySpec {
    pub id: String,
    pub bytes: [u8; 32],
}

pub fn valid_key_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_KEY_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
}

fn hex32(s: &str) -> Option<[u8; 32]> {
    let b = s.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let nib = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    };
    let mut out = [0u8; 32];
    for (i, pair) in b.chunks(2).enumerate() {
        out[i] = (nib(pair[0])? << 4) | nib(pair[1])?;
    }
    Some(out)
}

/// Parse a key list. An empty list is fine (a dev build has no keys).
pub fn parse_list(text: &str) -> Result<Vec<KeySpec>, String> {
    let mut out: Vec<KeySpec> = Vec::new();
    for entry in text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|e| !e.is_empty())
    {
        let (id, hex) = entry
            .split_once(':')
            .ok_or_else(|| format!("key entry {entry:.12}... has no ':'"))?;
        if !valid_key_id(id) {
            return Err(format!("bad key id {id:?}"));
        }
        if id.starts_with(TEST_KEY_PREFIX) {
            return Err(format!(
                "key id {id:?} is a test key; test keys must never be embedded in a build"
            ));
        }
        let bytes = hex32(hex).ok_or_else(|| format!("key {id:?} is not 64 hex digits"))?;
        if out.iter().any(|k| k.id == id) {
            return Err(format!("key id {id:?} is listed twice"));
        }
        out.push(KeySpec {
            id: id.to_string(),
            bytes,
        });
    }
    Ok(out)
}
