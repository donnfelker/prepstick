//! Builds update files. Never in the launcher that ships.
//!
//! Exists only with `cfg(test)` or the `builder` feature. The reader's tests use it, and
//! so does `tools/make-update` (`scripts/make-update.sh`), which builds real update files
//! with Donn's keys on his own computer. The launcher on the stick never enables the
//! feature (release builds are `cargo build -p prepstick-launcher`).
//!
//! Streams: the tar is written straight into the chunk sealer, which encrypts one chunk
//! at a time into a temp file beside `out`; then the header, signatures and body are
//! written out. No step holds more than one chunk in memory, and the only extra disk
//! space is the encrypted body (about the size of the update file).

use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};

/// The Ed25519 signing key type the builder takes, for tools that load keys from files.
pub use ed25519_dalek::SigningKey as Ed25519SigningKey;

use crate::format::{
    DEFAULT_CHUNK_SIZE, FORMAT_VERSION, Header, KEY_LEN, Kind, LauncherEntry, MAGIC, NONCE_LEN,
    NONCE_PREFIX_LEN, Recipient, chunk_aad, chunk_nonce, wrap_aad,
};

/// A launcher to put at the start of the body.
#[derive(Debug, Clone)]
pub struct LauncherSource {
    pub platform: String,
    /// File name inside `launcher/<platform>/`, e.g. `prepstick` or `prepstick.exe`.
    pub name: String,
    pub source: PathBuf,
}

/// A release file to put in the body after the launchers: `source` on disk, stored at
/// `path` (`/` separated, relative to the stick root, or `release.json`).
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: String,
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

/// Encrypts what is written to it in chunks of `chunk` bytes, as format 1 lays them out.
/// A full chunk is sealed only when more bytes arrive, so the last chunk is known when
/// [`Sealer::finish`] runs (it carries the last-chunk flag).
struct Sealer<W: Write> {
    cipher: XChaCha20Poly1305,
    prefix: [u8; NONCE_PREFIX_LEN],
    chunk: usize,
    buf: Vec<u8>,
    index: u64,
    out: W,
    hash: Sha256,
    body_bytes: u64,
    plain_bytes: u64,
}

impl<W: Write> Sealer<W> {
    fn new(key: &[u8; KEY_LEN], prefix: [u8; NONCE_PREFIX_LEN], chunk: usize, out: W) -> Self {
        Self {
            cipher: XChaCha20Poly1305::new_from_slice(key).expect("32-byte key"),
            prefix,
            chunk,
            buf: Vec::with_capacity(chunk),
            index: 0,
            out,
            hash: Sha256::new(),
            body_bytes: 0,
            plain_bytes: 0,
        }
    }

    fn seal(&mut self, last: bool) -> io::Result<()> {
        let sealed = self
            .cipher
            .encrypt(
                &chunk_nonce(&self.prefix, self.index),
                Payload {
                    msg: &self.buf,
                    aad: &chunk_aad(self.index, last),
                },
            )
            .expect("encryption");
        self.hash.update(&sealed);
        self.body_bytes += sealed.len() as u64;
        self.out.write_all(&sealed)?;
        self.index += 1;
        self.buf.clear();
        Ok(())
    }

    /// Seal the last chunk (one empty chunk for an empty body). Returns the writer, the
    /// body's SHA-256, `body_bytes` and `plain_bytes`.
    fn finish(mut self) -> io::Result<(W, [u8; 32], u64, u64)> {
        self.seal(true)?;
        self.out.flush()?;
        Ok((
            self.out,
            self.hash.finalize().into(),
            self.body_bytes,
            self.plain_bytes,
        ))
    }
}

impl<W: Write> Write for Sealer<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let mut rest = data;
        while !rest.is_empty() {
            if self.buf.len() == self.chunk {
                self.seal(false)?;
            }
            let take = (self.chunk - self.buf.len()).min(rest.len());
            self.buf.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
        }
        self.plain_bytes += data.len() as u64;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        // A partial chunk is sealed only by `finish`.
        Ok(())
    }
}

/// Build `out` from the files under `src` (relative paths kept; `release.json`, if any,
/// goes right after the launchers). Returns the header written.
pub fn build_update(src: &Path, opts: &BuildOptions, out: &Path) -> io::Result<Header> {
    let release = src.join("release.json");
    let mut entries = Vec::new();
    if release.is_file() {
        entries.push(Entry {
            path: "release.json".into(),
            source: release.clone(),
        });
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
        entries.push(Entry {
            path: rel,
            source: f,
        });
    }
    build_update_entries(&entries, opts, out)
}

/// Build `out` with the launchers in `opts`, then `entries` in the order given. Returns
/// the header written. The caller puts `release.json` first among `entries`.
pub fn build_update_entries(
    entries: &[Entry],
    opts: &BuildOptions,
    out: &Path,
) -> io::Result<Header> {
    let body_path = out.with_extension("body.tmp");
    let result = build_inner(entries, opts, out, &body_path);
    // The encrypted body is copied into `out`; never leave it behind, even on an error.
    let _ = std::fs::remove_file(&body_path);
    result
}

fn build_inner(
    entries: &[Entry],
    opts: &BuildOptions,
    out: &Path,
    body_path: &Path,
) -> io::Result<Header> {
    // 1 and 2. The plain tar (launchers, then the entries), encrypted in chunks as it is
    // written, hashing the ciphertext.
    let content_key: [u8; KEY_LEN] = random();
    let prefix: [u8; NONCE_PREFIX_LEN] = random();
    let sealer = Sealer::new(
        &content_key,
        prefix,
        opts.chunk_size as usize,
        BufWriter::new(File::create(body_path)?),
    );
    let mut tar = tar::Builder::new(sealer);
    let mut launchers = Vec::new();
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
    for e in entries {
        append(&mut tar, &e.source, &e.path)?;
    }
    let (body_writer, body_hash, body_bytes, plain_bytes) = tar.into_inner()?.finish()?;
    drop(body_writer);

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
            .unwrap_or_else(|| hex::encode(body_hash)),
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
    let mut body = File::open(body_path)?;
    io::copy(&mut body, &mut w)?;
    w.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok(header)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;
    use crate::format::UpdateFile;
    use crate::test_keys;

    /// The body read back through the frozen reader, with its whole-body hash checked.
    fn read_back(out: &Path) -> (Header, Vec<u8>) {
        let keys = test_keys::keys(&[1], &[1]);
        let v = UpdateFile::open(out).unwrap().verify(&keys).unwrap();
        let key = v.unwrap_key(&keys).unwrap();
        let mut body = v.body(&key).unwrap();
        let mut plain = Vec::new();
        body.read_to_end(&mut plain).unwrap();
        body.finish().unwrap();
        (v.header().clone(), plain)
    }

    /// Tar sizes that end exactly on a chunk boundary, one byte past it, and well inside
    /// one: the sealer must mark the right chunk as last and never write an empty chunk.
    #[test]
    fn chunk_boundaries_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        // One file of `n` bytes makes a tar of 512 + pad512(n) + 1024 bytes.
        for (n, chunks) in [(512usize, 2u64), (513, 3), (0, 2), (5000, 7)] {
            let src = dir.path().join(format!("f{n}"));
            std::fs::write(&src, vec![7u8; n]).unwrap();
            let mut o = BuildOptions::new("1.0.0");
            o.chunk_size = 1024;
            o.signing = vec![(test_keys::signing_id(1), test_keys::signing(1))];
            o.recipients = vec![(test_keys::launcher_id(1), test_keys::launcher(1))];
            let out = dir.path().join(format!("u{n}.prepstick-update"));
            let entries = [Entry {
                path: "a/b.bin".into(),
                source: src,
            }];
            let h = build_update_entries(&entries, &o, &out).unwrap();
            assert_eq!(h.plain_bytes.div_ceil(1024), chunks, "{n}");
            assert_eq!(h.body_bytes, h.plain_bytes + 16 * chunks, "{n}");
            assert!(
                !out.with_extension("body.tmp").exists(),
                "temp body removed"
            );
            let (_, plain) = read_back(&out);
            assert_eq!(plain.len() as u64, h.plain_bytes);
            let mut ar = tar::Archive::new(&plain[..]);
            let mut e = ar.entries().unwrap().next().unwrap().unwrap();
            assert_eq!(e.path().unwrap().to_str(), Some("a/b.bin"));
            let mut got = Vec::new();
            e.read_to_end(&mut got).unwrap();
            assert_eq!(got, vec![7u8; n]);
        }
    }

    #[test]
    fn entries_keep_their_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut entries = Vec::new();
        for name in ["release.json", "z/last.txt", "a/first.txt"] {
            let src = dir.path().join(name.replace('/', "_"));
            std::fs::write(&src, name).unwrap();
            entries.push(Entry {
                path: name.into(),
                source: src,
            });
        }
        let mut o = BuildOptions::new("1.0.0");
        o.signing = vec![(test_keys::signing_id(1), test_keys::signing(1))];
        o.recipients = vec![(test_keys::launcher_id(1), test_keys::launcher(1))];
        let out = dir.path().join("u.prepstick-update");
        let h = build_update_entries(&entries, &o, &out).unwrap();
        assert_eq!(h.entries_first, "release.json");
        let (_, plain) = read_back(&out);
        let mut ar = tar::Archive::new(&plain[..]);
        let names: Vec<String> = ar
            .entries()
            .unwrap()
            .map(|e| e.unwrap().path().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["release.json", "z/last.txt", "a/first.txt"]);
    }
}
