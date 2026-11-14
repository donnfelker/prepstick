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

/// Free bytes on the disk holding `path` (the nearest folder that exists). On Unix this
/// is `statvfs`: sysinfo's disk list asks macOS's CacheDelete daemon for each volume's
/// space, and a stuck daemon hung the launcher before it opened anything
/// (`docs/decisions/2026-11-14-free-space-statvfs.md`).
#[cfg(unix)]
pub fn free_space(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let existing = path.ancestors().find(|p| p.exists())?;
    let c = std::ffi::CString::new(existing.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c` is a valid NUL-terminated path; `st` is a plain C struct that
    // statvfs fills in, and is only read when the call succeeds.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
        return None;
    }
    #[allow(clippy::unnecessary_cast)] // the field types differ per platform
    Some(st.f_bavail as u64 * st.f_frsize as u64)
}

/// Free bytes on the disk holding `path`, from the longest matching mount point.
#[cfg(not(unix))]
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
#[cfg_attr(unix, allow(dead_code))]
pub fn pick_disk(path: &Path, disks: &[(PathBuf, u64)]) -> Option<u64> {
    disks
        .iter()
        .filter(|(mount, _)| path.starts_with(mount))
        .max_by_key(|(mount, _)| mount.components().count())
        .map(|(_, free)| *free)
}

/// Windows `canonicalize` returns `\\?\C:\...`; mount points are `C:\`.
#[cfg_attr(unix, allow(dead_code))]
fn strip_verbatim(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
}

/// Name prefix of a temporary profile folder in the OS temp folder.
pub const TEMP_PROFILE_PREFIX: &str = "prepstick-profile-";

/// Create a new, private temporary profile folder under `temp_root`:
/// `prepstick-profile-<random>`, made with `create_dir` (never reusing a folder or
/// following a symlink someone else left there) and mode 0700 on Unix. Tries a few
/// random names in case one is taken.
pub fn create_temp_profile_dir(temp_root: &Path) -> std::io::Result<PathBuf> {
    let mut last_err = None;
    for _ in 0..8 {
        let mut bytes = [0u8; 12];
        rand::fill(&mut bytes);
        let name: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let dir = temp_root.join(format!("{TEMP_PROFILE_PREFIX}{name}"));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&dir) {
            Ok(()) => {
                // create_dir never follows a symlink at the final component, but check
                // what is there before using it.
                let meta = std::fs::symlink_metadata(&dir)?;
                if !meta.is_dir() || meta.file_type().is_symlink() {
                    return Err(std::io::Error::other("temp profile is not a plain folder"));
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
                }
                return Ok(dir);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last_err = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::other("no free temp profile name")))
}

/// New files this process creates are owner-only (0600, folders 0700). Used with a
/// temporary profile, so SQLite, its WAL, logs, and settings are not readable by other
/// users of a shared temp folder. No-op off Unix.
fn owner_only_files() {
    #[cfg(unix)]
    // SAFETY: umask only changes the process file-creation mask; it cannot fail.
    unsafe {
        libc::umask(0o077);
    }
}

/// Copy `from` to a new owner-only file `to` (fails if `to` exists).
fn copy_private(from: &Path, to: &Path) -> std::io::Result<()> {
    let bytes = std::fs::read(from)?;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    std::io::Write::write_all(&mut opts.open(to)?, &bytes)
}

/// Decide the data folder. `writable` and `free` are injected so tests can fake them.
/// A temporary profile is a fresh private folder each run (see
/// [`create_temp_profile_dir`]); if even that cannot be made, the stick's folder is
/// returned with the warning, and the server reports the write errors.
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
            owner_only_files();
            let dir = match create_temp_profile_dir(temp_root) {
                Ok(d) => d,
                Err(e) => {
                    tracing::error!("could not create a temporary profile: {e}");
                    return Profile {
                        data: stick_data.clone(),
                        warning: Some(TEMP_PROFILE_WARNING.to_string()),
                        free_bytes,
                    };
                }
            };
            let temp = DataPaths::new(dir);
            // Carry over the user's settings so the same model is picked.
            if stick_data.settings().is_file() {
                let _ = copy_private(&stick_data.settings(), &temp.settings());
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
        assert_eq!(p.data.dir.parent(), Some(temp_dir.path()));
        assert!(
            p.data
                .dir
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(TEMP_PROFILE_PREFIX)
        );
        assert_eq!(p.warning.as_deref(), Some(TEMP_PROFILE_WARNING));
        assert!(p.data.settings().is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&p.data.dir), 0o700);
            assert_eq!(mode(&p.data.settings()), 0o600);
        }
        // A second run gets its own fresh folder.
        let q = choose(&stick, temp_dir.path(), |_| false, |_| Some(1000 * MB));
        assert_ne!(p.data.dir, q.data.dir);
    }

    /// A planted symlink with the prefix is never used: every run makes a new folder.
    #[cfg(unix)]
    #[test]
    fn temp_profile_ignores_planted_paths() {
        let temp_dir = tempfile::tempdir().unwrap();
        let target = temp_dir.path().join("attacker");
        std::fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(&target, temp_dir.path().join("prepstick-temp-profile"))
            .unwrap();
        let dir = create_temp_profile_dir(temp_dir.path()).unwrap();
        let meta = std::fs::symlink_metadata(&dir).unwrap();
        assert!(meta.is_dir() && !meta.file_type().is_symlink());
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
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
    fn free_space_of_a_real_and_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert!(free_space(dir.path()).is_some_and(|b| b > 0));
        // A data folder that is not made yet counts against its parent's disk.
        assert!(free_space(&dir.path().join("not/yet")).is_some());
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
