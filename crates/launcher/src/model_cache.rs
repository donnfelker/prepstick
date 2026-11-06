//! Optional "copy the model to this computer" cache (`Settings.cache_model_locally`).
//!
//! The copy lives in the user's local app-data folder (for example
//! `%LOCALAPPDATA%\Prep Stick\data\models` or `~/.local/share/prepstick/models`), with its
//! own `verified.json` so its checks never mix with the stick's.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Keep this much free after the copy.
pub const FREE_MARGIN_BYTES: u64 = 1024 * 1024 * 1024;

pub fn cache_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "Prep Stick").map(|d| d.data_local_dir().join("models"))
}

/// True when `dest` is missing or a different size from the source.
pub fn needs_copy(src_size: u64, dest: &Path) -> bool {
    std::fs::metadata(dest)
        .map(|m| m.len() != src_size)
        .unwrap_or(true)
}

pub fn has_room(free: Option<u64>, size: u64) -> bool {
    free.is_none_or(|f| f >= size.saturating_add(FREE_MARGIN_BYTES))
}

/// Copy `src` to `dest_dir/<name>` through a `.partial` file, then rename.
/// Blocking. `progress` gets 0.0 to 1.0.
pub fn copy_model(
    src: &Path,
    dest_dir: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f32),
) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dest_dir)?;
    let name = src
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let dest = dest_dir.join(name);
    let total = std::fs::metadata(src)?.len();
    if !needs_copy(total, &dest) {
        return Ok(dest);
    }
    let mut partial_name = name.to_os_string();
    partial_name.push(".partial");
    let partial = dest_dir.join(partial_name);
    let result = (|| {
        let mut input = std::fs::File::open(src)?;
        let mut out = std::fs::File::create(&partial)?;
        let mut buf = vec![0u8; 4 * 1024 * 1024];
        let mut done = 0u64;
        let mut last = -1.0f32;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
            }
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            done += n as u64;
            let p = (done as f64 / total.max(1) as f64) as f32;
            if p - last >= 0.01 {
                last = p;
                progress(p.min(1.0));
            }
        }
        out.sync_all()?;
        drop(out);
        std::fs::rename(&partial, &dest)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result.map(|()| dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_once() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("m.gguf");
        std::fs::write(&src, vec![7u8; 1000]).unwrap();
        let dest_dir = dir.path().join("cache");
        let no = AtomicBool::new(false);
        let mut calls = 0;
        let dest = copy_model(&src, &dest_dir, &no, |_| calls += 1).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap().len(), 1000);
        assert!(calls > 0);
        assert!(!dest_dir.join("m.gguf.partial").exists());
        let mut again = 0;
        copy_model(&src, &dest_dir, &no, |_| again += 1).unwrap();
        assert_eq!(again, 0);
    }

    #[test]
    fn cancelled_copy_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("m.gguf");
        std::fs::write(&src, b"abc").unwrap();
        let dest_dir = dir.path().join("cache");
        let yes = AtomicBool::new(true);
        assert!(copy_model(&src, &dest_dir, &yes, |_| {}).is_err());
        assert_eq!(std::fs::read_dir(&dest_dir).unwrap().count(), 0);
    }

    #[test]
    fn room_check() {
        assert!(has_room(None, 5));
        assert!(!has_room(Some(FREE_MARGIN_BYTES), 5));
        assert!(has_room(Some(FREE_MARGIN_BYTES + 5), 5));
        assert!(cache_dir().is_some());
    }
}
