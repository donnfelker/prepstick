//! One Prep Stick per data folder. A second launch (say, a second double-click while
//! it is loading) opens the running copy in the browser instead of starting another
//! engine. Two launchers on one stick would fight over `engine.pid`: the second
//! kills the first one's engine as stale.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LOCK_FILE: &str = "prepstick.lock";
/// Holds the running copy's browser URL (with its session token) while it runs.
const URL_FILE: &str = "session.url";
/// How long a second launch waits for the first to publish its URL.
const URL_WAIT: Duration = Duration::from_secs(15);

pub enum Acquire {
    /// This process owns the data folder. Keep the lock alive until exit.
    Owner(InstanceLock),
    /// Another copy is running; `url` is its address when it has published one.
    Running { url: Option<String> },
}

pub struct InstanceLock {
    _file: File,
    url_path: PathBuf,
}

impl InstanceLock {
    /// Record the browser URL so a second launch can open this copy.
    pub fn publish(&self, url: &str) {
        let write = || -> std::io::Result<()> {
            let tmp = self.url_path.with_extension("url.tmp");
            let mut opts = OpenOptions::new();
            opts.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            opts.open(&tmp)?.write_all(url.as_bytes())?;
            std::fs::rename(tmp, &self.url_path)
        };
        if let Err(e) = write() {
            tracing::warn!("could not record the session address: {e}");
        }
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.url_path);
    }
}

/// Take the data folder's lock, or find the copy that holds it. Filesystems that do
/// not support locking return `Err`; the caller then runs without the check.
pub fn acquire(data_dir: &Path) -> std::io::Result<Acquire> {
    std::fs::create_dir_all(data_dir)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_dir.join(LOCK_FILE))?;
    let url_path = data_dir.join(URL_FILE);
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => {
                return Ok(Acquire::Owner(InstanceLock {
                    _file: file,
                    url_path,
                }));
            }
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(e)) => return Err(e),
        }
        // Held: either a running copy, or a process that inherited the lock file
        // for a moment while starting a child. Prefer the running copy's address;
        // take the lock if it frees up first.
        if let Some(url) = read_url(&url_path) {
            return Ok(Acquire::Running { url: Some(url) });
        }
        if start.elapsed() >= URL_WAIT {
            return Ok(Acquire::Running { url: None });
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn read_url(path: &Path) -> Option<String> {
    let url = std::fs::read_to_string(path).ok()?;
    let url = url.trim();
    url.starts_with("http://127.0.0.1:")
        .then(|| url.to_string())
}

#[cfg(test)]
fn wait_for_url(path: &Path, wait: Duration) -> Option<String> {
    let start = Instant::now();
    loop {
        if let Some(url) = read_url(path) {
            return Some(url);
        }
        if start.elapsed() >= wait {
            return None;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_launch_finds_the_running_copy() {
        let dir = tempfile::tempdir().unwrap();
        let Acquire::Owner(lock) = acquire(dir.path()).unwrap() else {
            panic!("first launch should own the folder");
        };
        lock.publish("http://127.0.0.1:4000/?token=abc");
        match acquire(dir.path()).unwrap() {
            Acquire::Running { url } => {
                assert_eq!(url.as_deref(), Some("http://127.0.0.1:4000/?token=abc"))
            }
            Acquire::Owner(_) => panic!("second launch must not own the folder"),
        }
        drop(lock);
        assert!(!dir.path().join(URL_FILE).exists(), "URL removed on exit");
        assert!(matches!(acquire(dir.path()).unwrap(), Acquire::Owner(_)));
    }

    #[test]
    fn ignores_a_url_file_that_is_not_loopback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(URL_FILE);
        std::fs::write(&path, "http://example.com/").unwrap();
        assert_eq!(wait_for_url(&path, Duration::from_millis(300)), None);
    }
}
