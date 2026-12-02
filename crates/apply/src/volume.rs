//! The stick's volume: total and free bytes, cluster size, filesystem.
//!
//! Asked of one path only, never by listing disks (a stale network share can stall a
//! disk listing; `docs/decisions/2026-11-14-free-space-without-disk-listing.md`). Tests
//! swap in a fake through the [`Volume`] trait.

use std::io;
use std::path::Path;

/// Cluster size used when the OS does not say: a 64 GB exFAT stick's.
pub const DEFAULT_CLUSTER: u64 = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsKind {
    ExFat,
    Fat32,
    Ntfs,
    Apfs,
    HfsPlus,
    Ext,
    Other(String),
}

impl FsKind {
    /// From the name the OS reports (`exfat`, `msdos`, `vfat`, `FAT32`, `NTFS`, `apfs`).
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "exfat" => Self::ExFat,
            "msdos" | "vfat" | "fat32" | "fat" | "fat16" => Self::Fat32,
            "ntfs" | "ntfs3" | "fuseblk" | "ufsd_ntfs" => Self::Ntfs,
            "apfs" => Self::Apfs,
            "hfs" | "hfs+" => Self::HfsPlus,
            "ext2" | "ext3" | "ext4" => Self::Ext,
            other => Self::Other(other.to_string()),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::ExFat => "exFAT".into(),
            Self::Fat32 => "FAT32".into(),
            Self::Ntfs => "NTFS".into(),
            Self::Apfs => "APFS".into(),
            Self::HfsPlus => "Mac OS Extended".into(),
            Self::Ext => "ext4".into(),
            Self::Other(s) => s.clone(),
        }
    }

    /// Can it hold files over 4 GiB?
    pub fn large_files(&self) -> bool {
        !matches!(self, Self::Fat32)
    }

    /// A note for the Update screen when the stick works but other computers may not
    /// read it.
    pub fn note(&self) -> Option<String> {
        match self {
            Self::ExFat | Self::Fat32 => None,
            Self::Ntfs => Some(
                "This stick is NTFS. Prep Stick works, but Macs can only read it, not write to it."
                    .into(),
            ),
            Self::Apfs | Self::HfsPlus => Some(format!(
                "This stick is {}. Prep Stick works, but Windows and Linux computers can't read it.",
                self.label()
            )),
            _ => Some(format!(
                "This stick is {}. Prep Stick works, but other computers may not read it.",
                self.label()
            )),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VolumeInfo {
    pub total: u64,
    pub free: u64,
    /// Allocation unit; every file takes a whole number of these.
    pub cluster: u64,
    pub fs: FsKind,
    /// Largest file the filesystem holds; `None` for no practical limit.
    pub max_file: Option<u64>,
}

/// The file size limit of `fs` (FAT32: 4 GiB minus one byte).
pub fn max_file_for(fs: &FsKind) -> Option<u64> {
    (!fs.large_files()).then_some(prepstick_common::release::FAT32_MAX_FILE_BYTES)
}

impl VolumeInfo {
    /// `bytes` rounded up to whole clusters.
    pub fn on_disk(&self, bytes: u64) -> u64 {
        let c = self.cluster.max(1);
        bytes.div_ceil(c) * c
    }
}

/// Where the space numbers come from.
pub trait Volume: Send + Sync {
    /// The volume holding `path` (or its nearest existing parent).
    fn info(&self, path: &Path) -> io::Result<VolumeInfo>;
}

/// The real OS volume.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsVolume;

impl Volume for OsVolume {
    fn info(&self, path: &Path) -> io::Result<VolumeInfo> {
        let mut dir = path;
        while !dir.exists() {
            dir = dir
                .parent()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such volume"))?;
        }
        os_info(dir)
    }
}

#[cfg(unix)]
fn os_info(dir: &Path) -> io::Result<VolumeInfo> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path has a NUL byte"))?;
    let mut st = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `c` is a valid NUL-terminated path; statvfs writes `st` on success.
    if unsafe { libc::statvfs(c.as_ptr(), st.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: statvfs returned 0, so `st` is initialized.
    let st = unsafe { st.assume_init() };
    #[allow(clippy::unnecessary_cast)]
    let (frsize, bsize) = (st.f_frsize as u64, st.f_bsize as u64);
    #[allow(clippy::unnecessary_cast)]
    let (blocks, bavail) = (st.f_blocks as u64, st.f_bavail as u64);
    let unit = if frsize > 0 { frsize } else { bsize };
    let fs = fs_kind(&c);
    Ok(VolumeInfo {
        total: blocks * unit,
        free: bavail * unit,
        cluster: bsize.max(frsize).max(512),
        max_file: max_file_for(&fs),
        fs,
    })
}

#[cfg(target_os = "macos")]
fn fs_kind(c: &std::ffi::CStr) -> FsKind {
    let mut st = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: `c` is NUL-terminated; statfs writes `st` on success.
    if unsafe { libc::statfs(c.as_ptr(), st.as_mut_ptr()) } != 0 {
        return FsKind::Other("unknown".into());
    }
    // SAFETY: statfs returned 0.
    let st = unsafe { st.assume_init() };
    // SAFETY: f_fstypename is a NUL-terminated C string inside the struct.
    let name = unsafe { std::ffi::CStr::from_ptr(st.f_fstypename.as_ptr()) };
    FsKind::from_name(&name.to_string_lossy())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn fs_kind(c: &std::ffi::CStr) -> FsKind {
    let mut st = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: `c` is NUL-terminated; statfs writes `st` on success.
    if unsafe { libc::statfs(c.as_ptr(), st.as_mut_ptr()) } != 0 {
        return FsKind::Other("unknown".into());
    }
    // SAFETY: statfs returned 0.
    let st = unsafe { st.assume_init() };
    #[allow(clippy::unnecessary_cast)]
    match st.f_type as u64 {
        0x4d44 => FsKind::Fat32,
        0x2011_bab0 => FsKind::ExFat,
        0x5346_544e | 0x7366_746e => FsKind::Ntfs,
        0xef53 => FsKind::Ext,
        0x6573_5546 => FsKind::Other("fuse".into()),
        other => FsKind::Other(format!("0x{other:x}")),
    }
}

#[cfg(windows)]
fn os_info(dir: &Path) -> io::Result<VolumeInfo> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDiskFreeSpaceW, GetVolumeInformationW, GetVolumePathNameW,
    };
    let s = dir.to_string_lossy();
    let plain = match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC") => rest.to_string(),
        _ => s.into_owned(),
    };
    let wide: Vec<u16> = std::ffi::OsStr::new(&plain)
        .encode_wide()
        .chain([0])
        .collect();
    let (mut avail, mut total) = (0u64, 0u64);
    // SAFETY: `wide` is NUL-terminated; out pointers are valid or null.
    if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, std::ptr::null_mut()) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut root = [0u16; 261];
    // SAFETY: `root` holds 261 u16s, as passed.
    let have_root =
        unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), root.len() as u32) } != 0;
    let (mut spc, mut bps, mut free_c, mut total_c) = (0u32, 0u32, 0u32, 0u32);
    let mut cluster = DEFAULT_CLUSTER;
    let mut fs = FsKind::Other("unknown".into());
    if have_root {
        // SAFETY: `root` is NUL-terminated by GetVolumePathNameW.
        if unsafe {
            GetDiskFreeSpaceW(root.as_ptr(), &mut spc, &mut bps, &mut free_c, &mut total_c)
        } != 0
        {
            cluster = u64::from(spc) * u64::from(bps);
        }
        let mut name = [0u16; 64];
        // SAFETY: buffers are sized as passed; unused outputs are null.
        let ok = unsafe {
            GetVolumeInformationW(
                root.as_ptr(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                name.as_mut_ptr(),
                name.len() as u32,
            )
        };
        if ok != 0 {
            let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            fs = FsKind::from_name(&String::from_utf16_lossy(&name[..len]));
        }
    }
    Ok(VolumeInfo {
        total,
        free: avail,
        cluster: cluster.max(512),
        max_file: max_file_for(&fs),
        fs,
    })
}

/// TEST ONLY: a volume of a set size whose free space is that size minus what is under
/// `root` now (each file rounded to clusters), so writes and deletes move it as on a
/// real stick.
#[derive(Debug, Clone)]
pub struct FakeVolume {
    pub root: std::path::PathBuf,
    pub total: u64,
    pub cluster: u64,
    pub fs: FsKind,
    /// Bytes other programs hold on the volume (outside `root`).
    pub other_used: u64,
    /// Largest file, standing in for FAT32's 4 GiB in tests.
    pub max_file: Option<u64>,
}

impl FakeVolume {
    pub fn new(root: &Path, total: u64) -> Self {
        Self {
            root: root.to_path_buf(),
            total,
            cluster: 4096,
            fs: FsKind::ExFat,
            other_used: 0,
            max_file: None,
        }
    }
}

fn used_under(dir: &Path, cluster: u64) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut n = 0;
    for e in rd.flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => n += used_under(&e.path(), cluster),
            Ok(t) if t.is_file() => {
                let len = e.metadata().map_or(0, |m| m.len());
                n += len.div_ceil(cluster) * cluster;
            }
            _ => {}
        }
    }
    n
}

impl Volume for FakeVolume {
    fn info(&self, _path: &Path) -> io::Result<VolumeInfo> {
        let used = used_under(&self.root, self.cluster) + self.other_used;
        Ok(VolumeInfo {
            total: self.total,
            free: self.total.saturating_sub(used),
            cluster: self.cluster,
            fs: self.fs.clone(),
            max_file: self.max_file.or_else(|| max_file_for(&self.fs)),
        })
    }
}

/// True when `e` means the disk is full.
pub fn is_disk_full(e: &io::Error) -> bool {
    if e.kind() == io::ErrorKind::StorageFull || e.kind() == io::ErrorKind::QuotaExceeded {
        return true;
    }
    match e.raw_os_error() {
        #[cfg(unix)]
        Some(libc::ENOSPC) | Some(libc::EDQUOT) => true,
        // ERROR_HANDLE_DISK_FULL, ERROR_DISK_FULL
        #[cfg(windows)]
        Some(39) | Some(112) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_rules() {
        assert_eq!(FsKind::from_name("exfat"), FsKind::ExFat);
        assert_eq!(FsKind::from_name("msdos"), FsKind::Fat32);
        assert_eq!(FsKind::from_name("FAT32"), FsKind::Fat32);
        assert_eq!(FsKind::from_name("NTFS"), FsKind::Ntfs);
        assert!(!FsKind::Fat32.large_files());
        assert!(FsKind::ExFat.large_files());
        assert!(FsKind::ExFat.note().is_none());
        assert!(FsKind::Ntfs.note().unwrap().contains("NTFS"));
        assert!(FsKind::Apfs.note().unwrap().contains("APFS"));
    }

    #[test]
    fn os_volume_reports_this_disk() {
        let dir = tempfile::tempdir().unwrap();
        let v = OsVolume.info(&dir.path().join("not/there/yet")).unwrap();
        assert!(v.total > 0 && v.free <= v.total && v.cluster >= 512);
    }

    #[test]
    fn fake_volume_tracks_writes() {
        let dir = tempfile::tempdir().unwrap();
        let v = FakeVolume::new(dir.path(), 1 << 20);
        assert_eq!(v.info(dir.path()).unwrap().free, 1 << 20);
        std::fs::write(dir.path().join("a"), [0u8; 5000]).unwrap();
        assert_eq!(v.info(dir.path()).unwrap().free, (1 << 20) - 8192);
        let full = io::Error::from(io::ErrorKind::StorageFull);
        assert!(is_disk_full(&full));
        assert!(!is_disk_full(&io::Error::from(io::ErrorKind::NotFound)));
    }
}
