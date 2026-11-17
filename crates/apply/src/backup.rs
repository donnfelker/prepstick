//! The `data/` backup before an update: all of `data/` (chats, notes, settings, pins,
//! photos, added documents; plan D3), copied to `backups/pre-update-<from>-<to>/` or to
//! a folder on the computer. Written as `<name>.partial` and renamed when complete, so
//! a half-made backup is never mistaken for a whole one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::{Phase, Progress, ProgressFn};

/// Files in `data/` that are not data: the running copy's lock and address.
const SKIP: [&str; 2] = ["prepstick.lock", "session.url"];
pub const PREFIX: &str = "pre-update-";

/// Bytes and file count under `dir`, each file rounded up to `cluster`.
pub fn dir_size(dir: &Path, cluster: u64) -> (u64, u64) {
    let c = cluster.max(1);
    let mut bytes = 0;
    let mut files = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => {
                    if d == dir && SKIP.contains(&e.file_name().to_string_lossy().as_ref()) {
                        continue;
                    }
                    bytes += e.metadata().map_or(0, |m| m.len()).div_ceil(c) * c;
                    files += 1;
                }
                _ => {}
            }
        }
    }
    (bytes, files)
}

fn partial(p: &Path) -> PathBuf {
    let name = p
        .file_name()
        .map_or("backup".into(), |n| n.to_string_lossy());
    p.with_file_name(format!("{name}.partial"))
}

/// A new folder name under `parent`: `pre-update-<from>-<to>`, then `-2`, `-3`...
pub fn new_name(parent: &Path, from: &str, to: &str) -> PathBuf {
    let base = format!("{PREFIX}{from}-{to}");
    let mut p = parent.join(&base);
    let mut n = 2;
    while p.exists() || partial(&p).exists() {
        p = parent.join(format!("{base}-{n}"));
        n += 1;
    }
    p
}

fn copy_tree(from: &Path, to: &Path, top: bool, progress: &mut dyn FnMut(u64)) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let name = e.file_name();
        if top && SKIP.contains(&name.to_string_lossy().as_ref()) {
            continue;
        }
        let t = e.file_type()?;
        if t.is_dir() {
            copy_tree(&e.path(), &to.join(&name), false, progress)?;
        } else if t.is_file() {
            let n = fs::copy(e.path(), to.join(&name))?;
            progress(n);
        }
    }
    Ok(())
}

/// Copy `data` into a new folder under `parent`. Returns the folder, or `None` when
/// there is no `data/` or it is empty.
pub fn back_up(
    data: &Path,
    parent: &Path,
    from: &str,
    to: &str,
    progress: &ProgressFn,
) -> io::Result<Option<PathBuf>> {
    let (total, files) = dir_size(data, 1);
    if files == 0 {
        return Ok(None);
    }
    fs::create_dir_all(parent)?;
    let dest = new_name(parent, from, to);
    let part = partial(&dest);
    let mut done = 0u64;
    progress(Progress::new(Phase::BackingUp, 0, total));
    let r = copy_tree(data, &part, true, &mut |n| {
        done += n;
        progress(Progress::new(Phase::BackingUp, done, total));
    });
    if let Err(e) = r {
        let _ = fs::remove_dir_all(&part);
        return Err(e);
    }
    fs::rename(&part, &dest)?;
    Ok(Some(dest))
}

/// Put a backup back: `data/` becomes a copy of `backup`. The current `data/` is kept
/// beside it as `data.before-restore` until the copy is complete.
pub fn restore(backup: &Path, data: &Path) -> io::Result<()> {
    let aside = data.with_extension("before-restore");
    if aside.exists() {
        fs::remove_dir_all(&aside)?;
    }
    let had = data.exists();
    if had {
        fs::rename(data, &aside)?;
    }
    match copy_tree(backup, data, true, &mut |_| {}) {
        Ok(()) => {
            if had {
                fs::remove_dir_all(&aside)?;
            }
            Ok(())
        }
        Err(e) => {
            let _ = fs::remove_dir_all(data);
            if had {
                fs::rename(&aside, data)?;
            }
            Err(e)
        }
    }
}

/// `.update/backup.json`: the backup a run made for one update file, written as soon as
/// the backup is complete. A run that stops (disk full while extracting) and goes on
/// later reuses it instead of copying `data/` again. Deleted with the rest of `.update/`
/// at the end of the update, and when Prep Stick starts (the data may change after).
pub const MADE_FILE: &str = ".update/backup.json";

#[derive(serde::Serialize, serde::Deserialize)]
struct Made {
    body_sha256: String,
    path: PathBuf,
}

/// Record that `path` is a complete backup made for the update file with `body_sha256`.
pub fn record_made(root: &Path, body_sha256: &str, path: &Path) -> io::Result<()> {
    let json = serde_json::to_vec(&Made {
        body_sha256: body_sha256.to_string(),
        path: path.to_path_buf(),
    })
    .map_err(io::Error::other)?;
    crate::journal::write_atomic(&root.join(MADE_FILE), &json)
}

/// The backup already made for the update file with `body_sha256`, if it is still there.
pub fn made_for(root: &Path, body_sha256: &str) -> Option<PathBuf> {
    let m: Made = serde_json::from_slice(&fs::read(root.join(MADE_FILE)).ok()?).ok()?;
    (m.body_sha256 == body_sha256 && m.path.is_dir()).then_some(m.path)
}

/// Forget the backup recorded by [`record_made`] (the folder itself stays).
pub fn forget_made(root: &Path) {
    match fs::remove_file(root.join(MADE_FILE)) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!("could not delete {MADE_FILE}: {e}"),
    }
}

/// One `backups/pre-update-*` folder.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct BackupDir {
    pub name: String,
    pub bytes: u64,
    /// The most recent one (by modification time).
    pub newest: bool,
}

/// The backups on the stick, newest first.
pub fn list(backups: &Path) -> Vec<BackupDir> {
    let Ok(rd) = fs::read_dir(backups) else {
        return Vec::new();
    };
    let mut out: Vec<(std::time::SystemTime, BackupDir)> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            (name.starts_with(PREFIX) && !name.ends_with(".partial")).then(|| {
                let t = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                (
                    t,
                    BackupDir {
                        bytes: dir_size(&e.path(), 1).0,
                        name,
                        newest: false,
                    },
                )
            })
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.name.cmp(&a.1.name)));
    let mut out: Vec<BackupDir> = out.into_iter().map(|(_, b)| b).collect();
    if let Some(first) = out.first_mut() {
        first.newest = true;
    }
    out
}

/// Delete one backup folder by name (only `pre-update-*` folders under `backups`).
pub fn delete(backups: &Path, name: &str) -> io::Result<()> {
    if !name.starts_with(PREFIX) || name.contains(['/', '\\']) || name.contains("..") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a backup folder",
        ));
    }
    fs::remove_dir_all(backups.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap().flatten() {
                if e.file_type().unwrap().is_dir() {
                    stack.push(e.path());
                } else {
                    let rel = e
                        .path()
                        .strip_prefix(dir)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned();
                    out.push((rel, fs::read(e.path()).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn backup_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        fs::create_dir_all(data.join("images/chat1")).unwrap();
        fs::create_dir_all(data.join("documents")).unwrap();
        fs::write(data.join("app.sqlite"), b"chats").unwrap();
        fs::write(data.join("app.sqlite-wal"), b"wal").unwrap();
        fs::write(data.join("settings.json"), b"{}").unwrap();
        fs::write(data.join("images/chat1/p.jpg"), vec![7u8; 3000]).unwrap();
        fs::write(data.join("documents/my.pdf"), b"pdf").unwrap();
        fs::write(data.join("prepstick.lock"), b"").unwrap();
        let before = tree(&data);

        let backups = dir.path().join("backups");
        let b = back_up(&data, &backups, "1.0.0", "1.7.0", &|_| {})
            .unwrap()
            .unwrap();
        assert_eq!(b.file_name().unwrap(), "pre-update-1.0.0-1.7.0");
        assert!(!b.join("prepstick.lock").exists());
        // A second one gets a new name.
        let b2 = back_up(&data, &backups, "1.0.0", "1.7.0", &|_| {})
            .unwrap()
            .unwrap();
        assert_eq!(b2.file_name().unwrap(), "pre-update-1.0.0-1.7.0-2");

        // The data changes (an update migrates it badly), then the backup goes back.
        fs::write(data.join("app.sqlite"), b"broken").unwrap();
        fs::remove_dir_all(data.join("images")).unwrap();
        restore(&b, &data).unwrap();
        let after: Vec<_> = tree(&data).into_iter().collect();
        let before: Vec<_> = before
            .into_iter()
            .filter(|(p, _)| p != "prepstick.lock")
            .collect();
        assert_eq!(after, before);

        let l = list(&backups);
        assert_eq!(l.len(), 2);
        assert_eq!(l.iter().filter(|b| b.newest).count(), 1);
        delete(&backups, &l[1].name).unwrap();
        assert_eq!(list(&backups).len(), 1);
        assert!(delete(&backups, "../data").is_err());
    }

    #[test]
    fn empty_data_needs_no_backup() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        assert!(
            back_up(&data, &dir.path().join("b"), "a", "b", &|_| {})
                .unwrap()
                .is_none()
        );
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("prepstick.lock"), b"").unwrap();
        assert!(
            back_up(&data, &dir.path().join("b"), "a", "b", &|_| {})
                .unwrap()
                .is_none()
        );
    }
}
