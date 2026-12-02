//! SHA-256 checks of model files against `models/manifest.json`.
//!
//! Hashing a 3 to 7 GB file from a USB stick takes a while, so results are cached in
//! `verified.json` keyed by file name, size, and modification time. A later launch with
//! the same file skips hashing; a changed file (new size or mtime) is hashed again.

use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const CACHE_FILE: &str = "verified.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStamp {
    pub size: u64,
    /// Modification time in nanoseconds since the Unix epoch (0 when unknown).
    pub mtime_ns: u64,
}

impl FileStamp {
    pub fn of(path: &Path) -> io::Result<Self> {
        let meta = std::fs::metadata(path)?;
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        Ok(Self {
            size: meta.len(),
            mtime_ns,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedEntry {
    #[serde(flatten)]
    pub stamp: FileStamp,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedCache {
    /// Keyed by file name.
    pub files: BTreeMap<String, VerifiedEntry>,
}

impl VerifiedCache {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Atomic write (temp file, then rename).
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)
    }

    /// True when `name` was hashed before with this exact stamp and matched `sha256`.
    pub fn is_verified(&self, name: &str, stamp: FileStamp, sha256: &str) -> bool {
        self.files
            .get(name)
            .is_some_and(|e| e.stamp == stamp && e.sha256.eq_ignore_ascii_case(sha256))
    }

    pub fn record(&mut self, name: &str, stamp: FileStamp, sha256: &str) {
        self.files.insert(
            name.to_string(),
            VerifiedEntry {
                stamp,
                sha256: sha256.to_ascii_lowercase(),
            },
        );
    }

    pub fn forget(&mut self, name: &str) {
        self.files.remove(name);
    }
}

#[derive(Debug)]
pub enum HashError {
    Io(io::Error),
    Cancelled,
}

impl From<io::Error> for HashError {
    fn from(e: io::Error) -> Self {
        HashError::Io(e)
    }
}

/// Hash `path`, calling `progress(bytes_done)` as it goes. Stops early when `cancel` is set.
pub fn sha256_file(
    path: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> Result<String, HashError> {
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(HashError::Cancelled);
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        done += n as u64;
        progress(done);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Matched the manifest. `hashed` is false when the cache said so already.
    Ok {
        hashed: bool,
    },
    Missing,
    /// Size or hash does not match the manifest.
    Mismatch,
    Cancelled,
}

/// Verify `file_path` against `expected_sha` / `expected_size`, using and updating the
/// cache at `cache_path`. Blocking: call from `spawn_blocking`. `progress` gets 0.0 to 1.0.
pub fn verify(
    file_path: &Path,
    expected_sha: &str,
    expected_size: u64,
    cache_path: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f32),
) -> io::Result<Verdict> {
    let name = file_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stamp = match FileStamp::of(file_path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Verdict::Missing),
        Err(e) => return Err(e),
    };
    if expected_size > 0 && stamp.size != expected_size {
        return Ok(Verdict::Mismatch);
    }
    let mut cache = VerifiedCache::load(cache_path);
    if cache.is_verified(&name, stamp, expected_sha) {
        return Ok(Verdict::Ok { hashed: false });
    }
    let total = stamp.size.max(1);
    let mut last = -1.0f32;
    let hashed = match sha256_file(file_path, cancel, |done| {
        let p = (done as f64 / total as f64) as f32;
        if p - last >= 0.01 {
            last = p;
            progress(p.min(1.0));
        }
    }) {
        Ok(h) => h,
        Err(HashError::Cancelled) => return Ok(Verdict::Cancelled),
        Err(HashError::Io(e)) => return Err(e),
    };
    if hashed.eq_ignore_ascii_case(expected_sha) {
        cache.record(&name, stamp, expected_sha);
        if let Err(e) = cache.save(cache_path) {
            tracing::warn!("could not save {}: {e}", cache_path.display());
        }
        Ok(Verdict::Ok { hashed: true })
    } else {
        cache.forget(&name);
        let _ = cache.save(cache_path);
        Ok(Verdict::Mismatch)
    }
}

/// The message shown when a model file fails its check. Names the repair page; the app
/// never fetches it.
pub fn mismatch_message(file: &str, repair_url: &str) -> String {
    format!(
        "The model file {file} is damaged or incomplete, so chat cannot start. On a computer with internet access, visit {repair_url} to get a replacement. The library still works."
    )
}

pub fn missing_message(file: &str, repair_url: &str) -> String {
    format!(
        "The model file {file} is missing from the stick, so chat cannot start. On a computer with internet access, visit {repair_url} to get a replacement. The library still works."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha_of(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    #[test]
    fn hashes_then_uses_cache_then_rehashes_on_change() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("m.gguf");
        let cache = dir.path().join(CACHE_FILE);
        std::fs::write(&model, b"hello model").unwrap();
        let sha = sha_of(b"hello model");
        let no = AtomicBool::new(false);
        let mut seen = Vec::new();

        let v = verify(&model, &sha, 11, &cache, &no, |p| seen.push(p)).unwrap();
        assert_eq!(v, Verdict::Ok { hashed: true });
        assert_eq!(seen.last().copied(), Some(1.0));
        let stored = VerifiedCache::load(&cache);
        assert_eq!(stored.files["m.gguf"].stamp.size, 11);

        let v = verify(&model, &sha, 11, &cache, &no, |_| {}).unwrap();
        assert_eq!(v, Verdict::Ok { hashed: false });

        // Same size, different content and mtime: hashed again and rejected.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&model, b"HELLO MODEL").unwrap();
        let v = verify(&model, &sha, 11, &cache, &no, |_| {}).unwrap();
        assert_eq!(v, Verdict::Mismatch);
        assert!(!VerifiedCache::load(&cache).files.contains_key("m.gguf"));
    }

    #[test]
    fn cache_key_checks_stamp_and_hash() {
        let mut c = VerifiedCache::default();
        let s = FileStamp {
            size: 5,
            mtime_ns: 7,
        };
        c.record("a", s, "ABC");
        assert!(c.is_verified("a", s, "abc"));
        assert!(!c.is_verified(
            "a",
            FileStamp {
                size: 5,
                mtime_ns: 8
            },
            "abc"
        ));
        assert!(!c.is_verified(
            "a",
            FileStamp {
                size: 6,
                mtime_ns: 7
            },
            "abc"
        ));
        assert!(!c.is_verified("a", s, "abd"));
        assert!(!c.is_verified("b", s, "abc"));
    }

    #[test]
    fn size_mismatch_missing_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("m.gguf");
        let cache = dir.path().join(CACHE_FILE);
        let no = AtomicBool::new(false);
        assert_eq!(
            verify(&model, "x", 1, &cache, &no, |_| {}).unwrap(),
            Verdict::Missing
        );
        std::fs::write(&model, b"abc").unwrap();
        assert_eq!(
            verify(&model, "x", 99, &cache, &no, |_| {}).unwrap(),
            Verdict::Mismatch
        );
        let yes = AtomicBool::new(true);
        assert_eq!(
            verify(&model, "x", 3, &cache, &yes, |_| {}).unwrap(),
            Verdict::Cancelled
        );
    }

    #[test]
    fn messages_name_the_repair_url() {
        let m = mismatch_message("q.gguf", "https://prepstick.example/repair");
        assert!(m.contains("https://prepstick.example/repair"));
        assert!(m.contains("q.gguf"));
        assert!(!m.contains('\u{2014}') && !m.contains('\u{2013}'));
    }
}
