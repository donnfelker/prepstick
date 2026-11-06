//! Picks the data folder: the stick's `data/` when it is writable and has room,
//! otherwise a temporary profile in the OS temp folder.

use std::path::{Path, PathBuf};

use prepstick_common::DataPaths;

/// Below this the stick counts as full and a temporary profile is used.
pub const MIN_FREE_BYTES: u64 = 20 * 1024 * 1024;
/// Below this a warning is logged.
pub const LOW_FREE_BYTES: u64 = 200 * 1024 * 1024;

pub const TEMP_PROFILE_WARNING: &str = "Prep Stick cannot save to the stick (it is read-only or full), so this session uses a temporary folder on this computer. Chats from this session will not be on the stick.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub data: DataPaths,
    /// `Some` when `data` is a temporary profile.
    pub warning: Option<String>,
    /// Free bytes where `data` lives, when known.
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataCheck {
    Ok,
    /// Writable but under [`LOW_FREE_BYTES`].
    Low,
    ReadOnly,
    Full,
}

/// Classify the stick's data folder from a write probe and the free space there.
pub fn classify(writable: bool, free: Option<u64>) -> DataCheck {
    match (writable, free) {
        (false, _) => DataCheck::ReadOnly,
        (true, Some(f)) if f < MIN_FREE_BYTES => DataCheck::Full,
        (true, Some(f)) if f < LOW_FREE_BYTES => DataCheck::Low,
        _ => DataCheck::Ok,
    }
}

/// Create and remove a small file in `dir` (creating `dir` if needed).
pub fn probe_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".prepstick-write-test-{}", std::process::id()));
    let ok = std::fs::create_dir_all(dir).is_ok() && std::fs::write(&probe, b"ok").is_ok();
    let removed = std::fs::remove_file(&probe).is_ok();
    ok && removed
}

/// Free bytes on the disk holding `path`, from the longest matching mount point.
pub fn free_space(path: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let list: Vec<(PathBuf, u64)> = disks
        .iter()
        .map(|d| (d.mount_point().to_path_buf(), d.available_space()))
        .collect();
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    pick_disk(&strip_verbatim(&path), &list)
}

/// Pure part of [`free_space`]: the disk whose mount point is the longest prefix of `path`.
pub fn pick_disk(path: &Path, disks: &[(PathBuf, u64)]) -> Option<u64> {
    disks
        .iter()
        .filter(|(mount, _)| path.starts_with(mount))
        .max_by_key(|(mount, _)| mount.components().count())
        .map(|(_, free)| *free)
}

/// Windows `canonicalize` returns `\\?\C:\...`; mount points are `C:\`.
fn strip_verbatim(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

/// Where a temporary profile lives.
pub fn temp_profile_dir(temp_root: &Path) -> PathBuf {
    temp_root.join("prepstick-temp-profile")
}

/// Decide the data folder. `writable` and `free` are injected so tests can fake them.
pub fn choose(
    stick_data: &DataPaths,
    temp_root: &Path,
    writable: impl Fn(&Path) -> bool,
    free: impl Fn(&Path) -> Option<u64>,
) -> Profile {
    let ok = writable(&stick_data.dir);
    let free_bytes = if ok { free(&stick_data.dir) } else { None };
    match classify(ok, free_bytes) {
        DataCheck::Ok | DataCheck::Low => Profile {
            data: stick_data.clone(),
            warning: None,
            free_bytes,
        },
        DataCheck::ReadOnly | DataCheck::Full => {
            let temp = DataPaths::new(temp_profile_dir(temp_root));
            let _ = std::fs::create_dir_all(&temp.dir);
            // Carry over the user's settings so the same model is picked.
            if !temp.settings().exists() {
                let _ = std::fs::copy(stick_data.settings(), temp.settings());
            }
            Profile {
                free_bytes: free(&temp.dir),
                data: temp,
                warning: Some(TEMP_PROFILE_WARNING.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    #[test]
    fn classify_bands() {
        assert_eq!(classify(false, Some(10_000 * MB)), DataCheck::ReadOnly);
        assert_eq!(classify(true, Some(5 * MB)), DataCheck::Full);
        assert_eq!(classify(true, Some(100 * MB)), DataCheck::Low);
        assert_eq!(classify(true, Some(500 * MB)), DataCheck::Ok);
        assert_eq!(classify(true, None), DataCheck::Ok);
    }

    #[test]
    fn writable_stick_is_used() {
        let dir = tempfile::tempdir().unwrap();
        let stick = DataPaths::new(dir.path().join("data"));
        let p = choose(&stick, dir.path(), probe_writable, |_| Some(1000 * MB));
        assert_eq!(p.data, stick);
        assert!(p.warning.is_none());
        assert!(stick.dir.is_dir());
        // The probe file is gone.
        assert_eq!(std::fs::read_dir(&stick.dir).unwrap().count(), 0);
    }

    #[test]
    fn read_only_falls_back_to_temp_with_settings() {
        let stick_dir = tempfile::tempdir().unwrap();
        let temp_dir = tempfile::tempdir().unwrap();
        let stick = DataPaths::new(stick_dir.path().join("data"));
        std::fs::create_dir_all(&stick.dir).unwrap();
        std::fs::write(stick.settings(), br#"{"model_id":"m"}"#).unwrap();
        let p = choose(&stick, temp_dir.path(), |_| false, |_| Some(1000 * MB));
        assert_eq!(p.data.dir, temp_profile_dir(temp_dir.path()));
        assert_eq!(p.warning.as_deref(), Some(TEMP_PROFILE_WARNING));
        assert!(p.data.settings().is_file());
    }

    #[test]
    fn full_stick_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let stick = DataPaths::new(dir.path().join("data"));
        let p = choose(&stick, dir.path(), |_| true, |_| Some(MB));
        assert!(p.warning.is_some());
    }

    #[test]
    fn real_probe_on_read_only_dir() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let ro = dir.path().join("ro");
            std::fs::create_dir(&ro).unwrap();
            std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
            // Root ignores permissions, so only assert when the probe can tell.
            if std::fs::write(ro.join("x"), b"x").is_err() {
                assert!(!probe_writable(&ro));
            }
            std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn pick_longest_mount() {
        let disks = vec![
            (PathBuf::from("/"), 1),
            (PathBuf::from("/Volumes/PREPSTICK"), 2),
            (PathBuf::from("/Volumes"), 3),
        ];
        assert_eq!(
            pick_disk(Path::new("/Volumes/PREPSTICK/data"), &disks),
            Some(2)
        );
        assert_eq!(pick_disk(Path::new("/home/x"), &disks), Some(1));
        assert_eq!(pick_disk(Path::new("relative"), &disks), None);
    }

    #[test]
    fn strips_windows_verbatim_prefix() {
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\E:\data")),
            PathBuf::from(r"E:\data")
        );
        assert_eq!(strip_verbatim(Path::new("/x")), PathBuf::from("/x"));
    }
}
