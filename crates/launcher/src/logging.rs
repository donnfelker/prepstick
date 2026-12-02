//! Logging to `data/logs/prepstick.log` (and stderr in debug builds), plus the
//! size-capped file writer also used for `engine.log`.
//!
//! Each file is capped: when a write would push it past the cap, the file is moved to
//! `<name>.1` (replacing any older one) and a fresh file is started. Writes go straight
//! to the file with no user-space buffer, so nothing is lost if the stick is pulled.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

pub const APP_LOG_CAP: u64 = 5 * 1024 * 1024;
pub const ENGINE_LOG_CAP: u64 = 5 * 1024 * 1024;

pub struct CappedFile {
    path: PathBuf,
    file: File,
    written: u64,
    cap: u64,
}

impl CappedFile {
    pub fn open(path: &Path, cap: u64) -> io::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let existing = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if existing >= cap {
            rotate(path)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        let written = file.metadata().map(|m| m.len()).unwrap_or(0);
        Ok(Self {
            path: path.to_path_buf(),
            file,
            written,
            cap,
        })
    }

    fn roll(&mut self) -> io::Result<()> {
        self.file.flush()?;
        rotate(&self.path)?;
        self.file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.written = 0;
        Ok(())
    }
}

fn rotated_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".1");
    path.with_file_name(name)
}

fn rotate(path: &Path) -> io::Result<()> {
    let old = rotated_path(path);
    let _ = std::fs::remove_file(&old);
    match std::fs::rename(path, &old) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

impl Write for CappedFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.written > 0 && self.written + buf.len() as u64 > self.cap {
            self.roll()?;
        }
        let n = self.file.write(buf)?;
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// A capped log file shared between tasks (the engine's stdout and stderr pumps).
pub type SharedLog = Arc<Mutex<CappedFile>>;

pub fn open_shared(path: &Path, cap: u64) -> io::Result<SharedLog> {
    Ok(Arc::new(Mutex::new(CappedFile::open(path, cap)?)))
}

/// Append one line to a shared log. Errors are dropped: logging must never stop the app.
pub fn append_line(log: &SharedLog, line: &str) {
    if let Ok(mut f) = log.lock() {
        let _ = f.write_all(line.as_bytes());
        let _ = f.write_all(b"\n");
    }
}

/// Install the global tracing subscriber. Logs go to `<log_dir>/prepstick.log`; if that
/// cannot be opened, only stderr is used. Stderr is on in debug builds and on macOS and
/// Linux (where a terminal user can see it); release Windows builds have no console.
pub fn init(log_dir: &Path, level: &str) -> Option<PathBuf> {
    let filter = EnvFilter::try_new(level).unwrap_or_else(|_| EnvFilter::new("info"));
    // The audio decoders (voice input) note every odd chunk of every recording.
    let filter = match "symphonia=error".parse() {
        Ok(d) => filter.add_directive(d),
        Err(_) => filter,
    };
    let path = log_dir.join("prepstick.log");
    let file = CappedFile::open(&path, APP_LOG_CAP).ok();
    let opened = file.is_some().then(|| path.clone());
    let file_layer = file.map(|f| {
        fmt::layer()
            .with_ansi(false)
            .with_target(false)
            .with_writer(Mutex::new(f))
    });
    let stderr_layer = (cfg!(debug_assertions) || !cfg!(windows))
        .then(|| fmt::layer().with_writer(io::stderr).with_target(false));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr_layer)
        .try_init();
    opened
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_at_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logs").join("x.log");
        let mut f = CappedFile::open(&path, 10).unwrap();
        f.write_all(b"12345678").unwrap();
        f.write_all(b"abcdef").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abcdef");
        assert_eq!(std::fs::read(rotated_path(&path)).unwrap(), b"12345678");
    }

    #[test]
    fn rotates_oversized_file_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.log");
        std::fs::write(&path, vec![b'a'; 20]).unwrap();
        let mut f = CappedFile::open(&path, 10).unwrap();
        f.write_all(b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::read(rotated_path(&path)).unwrap().len(), 20);
    }
}
