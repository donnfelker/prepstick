//! The update file envelope, format 1. FROZEN: see `docs/update-file-format.md`.
//!
//! ```text
//! magic "PSUPDATE" (8) | format u16 LE | header_len u32 LE | header JSON
//! | sig_count u16 LE | sig_count x (key_id_len u16 LE | key_id | Ed25519 sig (64))
//! | body: sealed chunks
//! ```
//!
//! Every launcher ever shipped reads this. Changing anything here means a new format
//! version read alongside this one, and a decision record.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::Signature;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::error::UpdateError;
use crate::keys::Keys;
use crate::reader::BodyReader;
use crate::version::Version;

pub const MAGIC: &[u8; 8] = b"PSUPDATE";
pub const FORMAT_VERSION: u16 = 1;
/// File extension, without the dot.
pub const EXTENSION: &str = "prepstick-update";
/// Bytes before the header JSON: magic, format version, header length.
pub const PREFIX_LEN: u64 = 8 + 2 + 4;
pub const MAX_HEADER_BYTES: u32 = 4 * 1024 * 1024;
pub const MAX_SIGNATURES: u16 = 64;
pub const MAX_KEY_ID_BYTES: u16 = 64;
pub const SIGNATURE_LEN: usize = 64;
pub const KEY_LEN: usize = 32;
pub const NONCE_LEN: usize = 24;
pub const TAG_LEN: usize = 16;
/// Random per-file part of every chunk nonce; the other 8 bytes are the chunk index.
pub const NONCE_PREFIX_LEN: usize = 16;
/// A wrapped content key: 24-byte nonce + 32-byte key + 16-byte tag.
pub const WRAPPED_LEN: usize = NONCE_LEN + KEY_LEN + TAG_LEN;
pub const DEFAULT_CHUNK_SIZE: u32 = 1024 * 1024;
pub const MIN_CHUNK_SIZE: u32 = 1024;
pub const MAX_CHUNK_SIZE: u32 = 16 * 1024 * 1024;
/// Associated data prefix for a wrapped content key; the key id follows.
pub const WRAP_AAD: &[u8] = b"PSUPDATE key wrap v1\0";
/// Associated data prefix for a body chunk; the u64 LE index and a final flag byte follow.
pub const CHUNK_AAD: &[u8] = b"PSUPDATE chunk v1\0";

/// `full` or `addon`. Anything else (a kind added later) is `Unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Full,
    Addon,
    #[serde(other)]
    Unknown,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Full => "full",
            Kind::Addon => "addon",
            Kind::Unknown => "unknown",
        }
    }
}

/// The content key wrapped for one launcher key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipient {
    pub key_id: String,
    /// Base64 (standard, padded) of nonce (24) + XChaCha20-Poly1305 ciphertext and tag (48).
    pub wrapped: String,
}

/// The new launcher for one OS and CPU, at the start of the body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherEntry {
    /// `<os>-<arch>` as Rust names them: `macos-aarch64`, `windows-x86_64`, ...
    pub platform: String,
    /// Path of the entry in the body tar, `launcher/<platform>/<file>`.
    pub path: String,
    pub bytes: u64,
    /// Hex SHA-256 of the launcher file. The hand-off checks it, so it can trust the
    /// launcher without reading the rest of the body.
    pub sha256: String,
}

/// The signed, unencrypted header. Fields may be added within format 1 (readers ignore
/// unknown ones); none may be removed or change meaning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    /// Release version (semver).
    pub version: String,
    /// Release date, `YYYY-MM-DD`.
    pub released: String,
    pub kind: Kind,
    /// Component ids in this file (`app`, `model-standard`, `library-essentials`, ...).
    pub components: Vec<String>,
    /// Bytes of the encrypted body (all chunks with their tags).
    pub body_bytes: u64,
    /// Bytes of the plain tar stream.
    pub plain_bytes: u64,
    /// Plain bytes per chunk (the last chunk may be shorter).
    pub chunk_size: u32,
    /// Hex, 16 bytes: the random per-file part of the chunk nonces.
    pub nonce_prefix: String,
    /// Hex SHA-256 of the whole encrypted body.
    pub body_sha256: String,
    /// The smallest stick (total bytes) this release fits.
    pub min_stick_bytes: u64,
    /// Name of the first body entry (always a `launcher/` entry in a full file).
    pub entries_first: String,
    /// The launchers at the start of the body, in body order.
    pub launchers: Vec<LauncherEntry>,
    /// Ids of the keys that signed this file, in signature order.
    pub signing_key_ids: Vec<String>,
    pub recipients: Vec<Recipient>,
    /// Fields added by later releases, kept as they are.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// One signature block.
#[derive(Debug, Clone)]
pub struct SignatureEntry {
    pub key_id: String,
    pub signature: [u8; SIGNATURE_LEN],
}

/// The random key that encrypts one file's body. Zeroized on drop.
pub struct ContentKey(pub(crate) Zeroizing<[u8; KEY_LEN]>);

impl std::fmt::Debug for ContentKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ContentKey(..)")
    }
}

/// Chunk layout from the header: count, and the sealed length of the last chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub chunk_count: u64,
    pub sealed_chunk: u64,
    pub last_sealed: u64,
}

impl Layout {
    pub fn from_header(h: &Header) -> Result<Self, UpdateError> {
        if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&h.chunk_size) {
            return Err(UpdateError::damaged(format!(
                "chunk size {} is out of range",
                h.chunk_size
            )));
        }
        let sealed_chunk = u64::from(h.chunk_size) + TAG_LEN as u64;
        if h.body_bytes < TAG_LEN as u64 {
            return Err(UpdateError::damaged("the body is too short"));
        }
        let chunk_count = h.body_bytes.div_ceil(sealed_chunk);
        let last_sealed = h.body_bytes - (chunk_count - 1) * sealed_chunk;
        // Only a file with an empty body has an empty last chunk.
        if last_sealed < TAG_LEN as u64 || (chunk_count > 1 && last_sealed == TAG_LEN as u64) {
            return Err(UpdateError::damaged("the last chunk is malformed"));
        }
        if h.plain_bytes != h.body_bytes - chunk_count * TAG_LEN as u64 {
            return Err(UpdateError::damaged(
                "plain_bytes does not match the chunk layout",
            ));
        }
        Ok(Self {
            chunk_count,
            sealed_chunk,
            last_sealed,
        })
    }
}

fn hex_n<const N: usize>(s: &str, what: &str) -> Result<[u8; N], UpdateError> {
    let mut out = [0u8; N];
    hex::decode_to_slice(s, &mut out)
        .map_err(|_| UpdateError::damaged(format!("{what} is not {N} hex bytes")))?;
    Ok(out)
}

fn check_header(h: &Header) -> Result<(), UpdateError> {
    h.version
        .parse::<Version>()
        .map_err(UpdateError::damaged)?;
    Layout::from_header(h)?;
    hex_n::<NONCE_PREFIX_LEN>(&h.nonce_prefix, "nonce_prefix")?;
    hex_n::<32>(&h.body_sha256, "body_sha256")?;
    for l in &h.launchers {
        hex_n::<32>(&l.sha256, "a launcher sha256")?;
        if !l.path.starts_with(&format!("launcher/{}/", l.platform)) {
            return Err(UpdateError::damaged(format!(
                "launcher path {} is not under launcher/{}/",
                l.path, l.platform
            )));
        }
    }
    if let Some(first) = h.launchers.first()
        && first.path != h.entries_first
    {
        return Err(UpdateError::damaged(
            "entries_first is not the first launcher",
        ));
    }
    Ok(())
}

/// Per-chunk nonce: the file's 16-byte prefix, then the chunk index (u64 LE).
pub fn chunk_nonce(prefix: &[u8; NONCE_PREFIX_LEN], index: u64) -> XNonce {
    let mut n = [0u8; NONCE_LEN];
    n[..NONCE_PREFIX_LEN].copy_from_slice(prefix);
    n[NONCE_PREFIX_LEN..].copy_from_slice(&index.to_le_bytes());
    XNonce::from(n)
}

/// Per-chunk associated data: [`CHUNK_AAD`], the index (u64 LE), 1 for the last chunk else 0.
pub fn chunk_aad(index: u64, last: bool) -> Vec<u8> {
    let mut a = Vec::with_capacity(CHUNK_AAD.len() + 9);
    a.extend_from_slice(CHUNK_AAD);
    a.extend_from_slice(&index.to_le_bytes());
    a.push(u8::from(last));
    a
}

/// Associated data for a wrapped content key: [`WRAP_AAD`] then the key id.
pub fn wrap_aad(key_id: &str) -> Vec<u8> {
    let mut a = WRAP_AAD.to_vec();
    a.extend_from_slice(key_id.as_bytes());
    a
}

fn read_u16(r: &mut impl Read) -> Result<u16, UpdateError> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b).map_err(short)?;
    Ok(u16::from_le_bytes(b))
}

fn read_u32(r: &mut impl Read) -> Result<u32, UpdateError> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(short)?;
    Ok(u32::from_le_bytes(b))
}

fn short(e: std::io::Error) -> UpdateError {
    if e.kind() == std::io::ErrorKind::UnexpectedEof {
        UpdateError::damaged("the file ends early")
    } else {
        UpdateError::Io(e)
    }
}

/// An update file whose header and signatures have been read, not yet verified.
#[derive(Debug, Clone)]
pub struct UpdateFile {
    pub path: PathBuf,
    pub header: Header,
    pub signatures: Vec<SignatureEntry>,
    /// SHA-256 of everything before the signatures: what each signature signs.
    signed_digest: [u8; 32],
    body_offset: u64,
}

impl UpdateFile {
    /// Read the magic, format version, header and signatures. Needs no keys and reads a
    /// few KB, whatever the file's size.
    pub fn open(path: &Path) -> Result<Self, UpdateError> {
        let mut f = File::open(path)?;
        let file_len = f.metadata()?.len();
        let mut magic = [0u8; 8];
        match f.read_exact(&mut magic) {
            Ok(()) if &magic == MAGIC => {}
            Ok(()) => return Err(UpdateError::NotAnUpdate),
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(UpdateError::NotAnUpdate);
            }
            Err(e) => return Err(e.into()),
        }
        let format = read_u16(&mut f)?;
        if format != FORMAT_VERSION {
            // Format 0 never existed; anything else is from a later launcher.
            return Err(if format == 0 {
                UpdateError::damaged("format version 0")
            } else {
                UpdateError::NewerFormat(format)
            });
        }
        let header_len = read_u32(&mut f)?;
        if header_len == 0 || header_len > MAX_HEADER_BYTES {
            return Err(UpdateError::damaged(format!(
                "header length {header_len} is out of range"
            )));
        }
        let mut header_bytes = vec![0u8; header_len as usize];
        f.read_exact(&mut header_bytes).map_err(short)?;
        let mut digest = Sha256::new();
        digest.update(MAGIC);
        digest.update(format.to_le_bytes());
        digest.update(header_len.to_le_bytes());
        digest.update(&header_bytes);
        let signed_digest: [u8; 32] = digest.finalize().into();
        let header: Header = serde_json::from_slice(&header_bytes)
            .map_err(|e| UpdateError::damaged(format!("header: {e}")))?;
        check_header(&header)?;

        let count = read_u16(&mut f)?;
        if count == 0 || count > MAX_SIGNATURES {
            return Err(UpdateError::damaged(format!(
                "{count} signatures is out of range"
            )));
        }
        let mut signatures = Vec::with_capacity(count as usize);
        let mut sig_bytes = 0u64;
        for _ in 0..count {
            let id_len = read_u16(&mut f)?;
            if id_len == 0 || id_len > MAX_KEY_ID_BYTES {
                return Err(UpdateError::damaged("bad signing key id length"));
            }
            let mut id = vec![0u8; id_len as usize];
            f.read_exact(&mut id).map_err(short)?;
            let key_id = String::from_utf8(id)
                .map_err(|_| UpdateError::damaged("signing key id is not UTF-8"))?;
            let mut signature = [0u8; SIGNATURE_LEN];
            f.read_exact(&mut signature).map_err(short)?;
            sig_bytes += 2 + u64::from(id_len) + SIGNATURE_LEN as u64;
            signatures.push(SignatureEntry { key_id, signature });
        }
        let body_offset = PREFIX_LEN + u64::from(header_len) + 2 + sig_bytes;
        if body_offset.checked_add(header.body_bytes) != Some(file_len) {
            return Err(UpdateError::damaged(format!(
                "the file is {file_len} bytes; the header says {}",
                body_offset.saturating_add(header.body_bytes)
            )));
        }
        Ok(Self {
            path: path.to_path_buf(),
            header,
            signatures,
            signed_digest,
            body_offset,
        })
    }

    /// Where the body starts.
    pub fn body_offset(&self) -> u64 {
        self.body_offset
    }

    pub fn version(&self) -> Version {
        // check_header parsed it already.
        self.header
            .version
            .parse()
            .expect("version checked in open")
    }

    /// Check the signatures. At least one signature by a key in `keys.signing` must
    /// verify; signatures by unknown key ids are ignored. Since the header holds
    /// `body_sha256`, this also pins the body (checked as it is read).
    pub fn verify(self, keys: &Keys) -> Result<VerifiedUpdate, UpdateError> {
        if keys.is_empty() {
            return Err(UpdateError::NoKeys);
        }
        let ok = self.signatures.iter().any(|s| {
            keys.signing_key(&s.key_id).is_some_and(|k| {
                k.verify_strict(&self.signed_digest, &Signature::from_bytes(&s.signature))
                    .is_ok()
            })
        });
        if !ok {
            return Err(UpdateError::UntrustedSignature);
        }
        Ok(VerifiedUpdate { file: self })
    }
}

/// An update file with a verified signature. Only this can be decrypted.
#[derive(Debug, Clone)]
pub struct VerifiedUpdate {
    pub file: UpdateFile,
}

impl VerifiedUpdate {
    pub fn header(&self) -> &Header {
        &self.file.header
    }

    /// Find a recipient entry for one of this launcher's keys and unwrap the content key.
    pub fn unwrap_key(&self, keys: &Keys) -> Result<ContentKey, UpdateError> {
        let mut held = false;
        for r in &self.file.header.recipients {
            let Some(k) = keys.launcher.iter().find(|k| k.id == r.key_id) else {
                continue;
            };
            held = true;
            let raw = B64
                .decode(&r.wrapped)
                .map_err(|_| UpdateError::damaged("a wrapped key is not base64"))?;
            if raw.len() != WRAPPED_LEN {
                return Err(UpdateError::damaged("a wrapped key has the wrong length"));
            }
            let (nonce, ct) = raw.split_at(NONCE_LEN);
            let nonce: [u8; NONCE_LEN] = nonce.try_into().expect("split at NONCE_LEN");
            let cipher = XChaCha20Poly1305::new_from_slice(k.bytes()).expect("32-byte key");
            let aad = wrap_aad(&r.key_id);
            if let Ok(plain) = cipher.decrypt(
                &XNonce::from(nonce),
                Payload {
                    msg: ct,
                    aad: &aad,
                },
            ) {
                let plain = Zeroizing::new(plain);
                let mut key = Zeroizing::new([0u8; KEY_LEN]);
                key.copy_from_slice(&plain);
                return Ok(ContentKey(key));
            }
        }
        if held {
            Err(UpdateError::damaged("the wrapped content key does not open"))
        } else {
            Err(UpdateError::NotForThisLauncher)
        }
    }

    /// A reader that decrypts the body chunk by chunk. It hashes the encrypted body as it
    /// goes; nothing read from it may be committed until [`BodyReader::finish`] succeeds.
    pub fn body(&self, key: &ContentKey) -> Result<BodyReader, UpdateError> {
        let mut f = File::open(&self.file.path)?;
        f.seek(SeekFrom::Start(self.file.body_offset))?;
        BodyReader::new(f, &self.file.header, key)
    }
}
