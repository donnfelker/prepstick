//! Polite, cached HTTP GETs for fetchers.
//!
//! The workspace bans TLS crates (cargo-deny), so this build tool shells out to the
//! system `curl` instead of linking an HTTPS client. Every response is cached under
//! `<cache>/<sha256 of url>` so re-running a fetcher does not hit the server again.
//! Requests are sequential with a pause between them, retried with backoff by curl,
//! and carry a User-Agent that names the project.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

pub const USER_AGENT: &str = "PrepStickLibraryBuild/0.1 (offline reference library build; build-time fetch, one request at a time)";

pub struct Http {
    cache: PathBuf,
    delay: Duration,
    last: Option<Instant>,
}

impl Http {
    /// `cache` is created if missing. `delay` is the pause between network requests.
    pub fn new(cache: &Path, delay: Duration) -> Result<Self> {
        std::fs::create_dir_all(cache).with_context(|| format!("creating {}", cache.display()))?;
        Ok(Self {
            cache: cache.to_path_buf(),
            delay,
            last: None,
        })
    }

    pub fn cache_path(&self, url: &str) -> PathBuf {
        let h = hex::encode(Sha256::digest(url.as_bytes()));
        self.cache.join(&h[..32])
    }

    /// GET `url` into the cache (if not there already) and return the cached path.
    pub fn get_file(&mut self, url: &str) -> Result<PathBuf> {
        let path = self.cache_path(url);
        if path.is_file() && std::fs::metadata(&path)?.len() > 0 {
            return Ok(path);
        }
        if let Some(t) = self.last {
            let wait = self.delay.saturating_sub(t.elapsed());
            std::thread::sleep(wait);
        }
        self.last = Some(Instant::now());
        let tmp = path.with_extension("part");
        let out = Command::new("curl")
            .args([
                "--silent",
                "--show-error",
                "--location",
                "--fail",
                "--compressed",
                "--http1.1",
                "--retry",
                "4",
                "--retry-delay",
                "5",
                "--retry-connrefused",
                "--connect-timeout",
                "30",
                "--max-time",
                "3600",
                "--user-agent",
                USER_AGENT,
                "--output",
            ])
            .arg(&tmp)
            .arg(url)
            .output()
            .context("running curl (is it installed?)")?;
        if !out.status.success() {
            let _ = std::fs::remove_file(&tmp);
            bail!(
                "GET {url} failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        std::fs::rename(&tmp, &path)?;
        Ok(path)
    }

    pub fn get_bytes(&mut self, url: &str) -> Result<Vec<u8>> {
        let p = self.get_file(url)?;
        Ok(std::fs::read(p)?)
    }

    pub fn get_text(&mut self, url: &str) -> Result<String> {
        let b = self.get_bytes(url)?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }
}
