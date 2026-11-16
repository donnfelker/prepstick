//! TEST ONLY, never ship. Builds update files so the reader is tested end to end.
//!
//! Exists only with `cfg(test)` or the `builder` feature; the launcher on the stick never
//! enables it. Real update files are built by `scripts/make-update.sh` (U3) with Donn's
//! keys on his own computer.
//!
//! Streams: the tar goes to a temp file, the body is encrypted chunk by chunk into a
//! second temp file, then the header, signatures and body are written out. No step holds
//! more than one chunk in memory.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};

use crate::format::{
    DEFAULT_CHUNK_SIZE, FORMAT_VERSION, Header, KEY_LEN, Kind, LauncherEntry, MAGIC,
    NONCE_LEN, NONCE_PREFIX_LEN, Recipient, chunk_aad, chunk_nonce, wrap_aad,
};

/// A launcher to put at the start of the body.
#[derive(Debug, Clone)]
pub struct LauncherSource {
    pub platform: String,
    /// File name inside `launcher/<platform>/`, e.g. `prepstick` or `prepstick.exe`.
    pub name: String,
    pub source: PathBuf,
}

/// What to build.
pub struct BuildOptions {
    pub version: String,
    pub released: String,
    pub kind: Kind,
    pub components: Vec<String>,
    pub chunk_size: u32,
    pub min_stick_bytes: u64,
    pub launchers: Vec<LauncherSource>,
    /// Signing keys, in signature order.
    pub signing: Vec<(String, SigningKey)>,
    /// Launcher keys to wrap the content key for.
    pub recipients: Vec<(String, [u8; KEY_LEN])>,
    /// Test hook: write this `body_sha256` instead of the real one.
    pub body_sha256_override: Option<String>,
    /// Test hook: write this launcher hash in the header instead of the real one.
    pub launcher_sha256_override: Option<String>,
    /// Test hook: write this format version instead of 1.
    pub format_version: u16,
}

impl BuildOptions {
    pub fn new(version: &str) -> Self {
        Self {
            version: version.into(),
            released: "2026-11-15".into(),
            kind: Kind::Full,
            components: vec!["app".into()],
            chunk_size: DEFAULT_CHUNK_SIZE,
            min_stick_bytes: 64_000_000_000,
            launchers: Vec::new(),
            signing: Vec::new(),
            recipients: Vec::new(),
            body_sha256_override: None,
            launcher_sha256_override: None,
            format_version: FORMAT_VERSION,
        }
    }
}

fn files_under(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let t = e.file_type()?;
            if t.is_dir() {
                stack.push(e.path());
            } else if t.is_file() {
                out.push(e.path());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// SHA-256 (hex) and length of everything `r` yields.
pub fn sha256_read(mut r: impl Read) -> io::Result<(String, u64)> {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0u64;
    loop {
        let k = r.read(&mut buf)?;
        if k == 0 {
            break;
        }
        h.update(&buf[..k]);
        n += k as u64;
    }
    Ok((hex::encode(h.finalize()), n))
}

fn sha256_file(p: &Path) -> io::Result<(String, u64)> {
    sha256_read(File::open(p)?)
}

fn append(tar: &mut tar::Builder<impl Write>, src: &Path, name: &str) -> io::Result<()> {
    let mut f = File::open(src)?;
    let mut h = tar::Header::new_gnu();
    h.set_size(f.metadata()?.len());
    h.set_mode(0o644);
    h.set_mtime(0);
    h.set_entry_type(tar::EntryType::Regular);
    tar.append_data(&mut h, name, &mut f)
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    rand::fill(&mut b);
    b
}

/// Build `out` from the files under `src` (relative paths kept; `release.json`, if any,
/// goes right after the launchers). Returns the header written.
pub fn build_update(src: &Path, opts: &BuildOptions, out: &Path) -> io::Result<Header> {
    let tar_path = out.with_extension("tar.tmp");
    let body_path = out.with_extension("body.tmp");

    // 1. The plain tar: launchers, release.json, then the files.
    let mut launchers = Vec::new();
    {
        let mut tar = tar::Builder::new(BufWriter::new(File::create(&tar_path)?));
        for l in &opts.launchers {
            let path = format!("launcher/{}/{}", l.platform, l.name);
            let (sha, bytes) = sha256_file(&l.source)?;
            append(&mut tar, &l.source, &path)?;
            launchers.push(LauncherEntry {
                platform: l.platform.clone(),
                path,
                bytes,
                sha256: opts.launcher_sha256_override.clone().unwrap_or(sha),
            });
        }
        let release = src.join("release.json");
        if release.is_file() {
            append(&mut tar, &release, "release.json")?;
        }
        for f in files_under(src)? {
            if f == release {
                continue;
            }
            let rel = f
                .strip_prefix(src)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            append(&mut tar, &f, &rel)?;
        }
        tar.into_inner()?.flush()?;
    }
    let plain_bytes = std::fs::metadata(&tar_path)?.len();

    // 2. Encrypt in chunks, hashing the ciphertext.
    let content_key: [u8; KEY_LEN] = random();
    let prefix: [u8; NONCE_PREFIX_LEN] = random();
    let cipher = XChaCha20Poly1305::new_from_slice(&content_key).expect("32-byte key");
    let chunk = opts.chunk_size as usize;
    let chunk_count = plain_bytes.div_ceil(chunk as u64).max(1);
    let mut body_hash = Sha256::new();
    let mut body_bytes = 0u64;
    {
        let mut input = BufReader::new(File::open(&tar_path)?);
        let mut output = BufWriter::new(File::create(&body_path)?);
        let mut buf = vec![0u8; chunk];
        for index in 0..chunk_count {
            let want = if index + 1 == chunk_count {
                (plain_bytes - index * chunk as u64) as usize
            } else {
                chunk
            };
            input.read_exact(&mut buf[..want])?;
            let sealed = cipher
                .encrypt(
                    &chunk_nonce(&prefix, index),
                    Payload {
                        msg: &buf[..want],
                        aad: &chunk_aad(index, index + 1 == chunk_count),
                    },
                )
                .expect("encryption");
            body_hash.update(&sealed);
            body_bytes += sealed.len() as u64;
            output.write_all(&sealed)?;
        }
        output.flush()?;
    }
    std::fs::remove_file(&tar_path)?;

    // 3. Header, wrapped keys, signatures.
    let recipients = opts
        .recipients
        .iter()
        .map(|(id, key)| {
            let nonce: [u8; NONCE_LEN] = random();
            let c = XChaCha20Poly1305::new_from_slice(key).expect("32-byte key");
            let ct = c
                .encrypt(
                    &XNonce::from(nonce),
                    Payload {
                        msg: &content_key,
                        aad: &wrap_aad(id),
                    },
                )
                .expect("encryption");
            let mut raw = nonce.to_vec();
            raw.extend_from_slice(&ct);
            Recipient {
                key_id: id.clone(),
                wrapped: B64.encode(raw),
            }
        })
        .collect();
    let header = Header {
        version: opts.version.clone(),
        released: opts.released.clone(),
        kind: opts.kind,
        components: opts.components.clone(),
        body_bytes,
        plain_bytes,
        chunk_size: opts.chunk_size,
        nonce_prefix: hex::encode(prefix),
        body_sha256: opts
            .body_sha256_override
            .clone()
            .unwrap_or_else(|| hex::encode(body_hash.finalize())),
        min_stick_bytes: opts.min_stick_bytes,
        entries_first: launchers
            .first()
            .map(|l| l.path.clone())
            .unwrap_or_else(|| "release.json".into()),
        launchers,
        signing_key_ids: opts.signing.iter().map(|(id, _)| id.clone()).collect(),
        recipients,
        extra: Default::default(),
    };
    let header_bytes = serde_json::to_vec(&header)?;
    let header_len = u32::try_from(header_bytes.len()).expect("header fits u32");
    let mut prefix_bytes = Vec::new();
    prefix_bytes.extend_from_slice(MAGIC);
    prefix_bytes.extend_from_slice(&opts.format_version.to_le_bytes());
    prefix_bytes.extend_from_slice(&header_len.to_le_bytes());
    prefix_bytes.extend_from_slice(&header_bytes);
    let digest: [u8; 32] = Sha256::digest(&prefix_bytes).into();

    let mut w = BufWriter::new(File::create(out)?);
    w.write_all(&prefix_bytes)?;
    w.write_all(&(opts.signing.len() as u16).to_le_bytes())?;
    for (id, key) in &opts.signing {
        w.write_all(&(id.len() as u16).to_le_bytes())?;
        w.write_all(id.as_bytes())?;
        w.write_all(&key.sign(&digest).to_bytes())?;
    }
    let mut body = File::open(&body_path)?;
    body.seek(SeekFrom::Start(0))?;
    io::copy(&mut body, &mut w)?;
    w.flush()?;
    drop(body);
    std::fs::remove_file(&body_path)?;
    Ok(header)
}
