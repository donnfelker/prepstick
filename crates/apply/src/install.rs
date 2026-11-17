//! Install: a full update file onto an empty drive (the digital edition, "Prep Stick
//! Maker"; `docs/digital-edition.md`). The apply engine does the work: an empty volume
//! has no `VERSION`, so [`prepare`] picks [`Mode::Install`], nothing is checked or backed
//! up, and every file of the release is written, launchers and `README.txt` included.
//! This module adds the checks a blank drive needs first: the filesystem, emptiness and
//! size, and after the commit, the executable bit on the launchers.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use prepstick_common::release::Release;
use prepstick_update::format::Header;
use prepstick_update::{Keys, Kind};

use crate::error::ApplyError;
use crate::hooks::Hooks;
use crate::journal::{self, UPDATE_DIR};
use crate::plan::Choices;
use crate::prepare::{Mode, prepare};
use crate::run::Outcome;
use crate::volume::{FsKind, Volume, VolumeInfo};
use crate::{ProgressFn, fmt_bytes};

/// Root files every stick needs: an installed stick with none of these can't start.
pub const ROOT_LAUNCHERS: [&str; 3] = ["Start Prep Stick.exe", "Prep Stick.app", "start-linux.sh"];

/// Names at a drive's root that the OS makes on its own. A drive holding only these is
/// empty.
fn os_made(name: &str) -> bool {
    name.starts_with("._")
        || matches!(
            name,
            ".DS_Store"
                | ".fseventsd"
                | ".Spotlight-V100"
                | ".Trashes"
                | ".TemporaryItems"
                | ".DocumentRevisions-V100"
                | ".metadata_never_index"
                | ".VolumeIcon.icns"
                | "System Volume Information"
                | "$RECYCLE.BIN"
                | "lost+found"
        )
}

/// Plain steps to reformat a drive as exFAT on this computer's OS.
pub fn reformat_steps() -> &'static str {
    if cfg!(target_os = "windows") {
        "To reformat it on Windows: open File Explorer, right-click the drive, choose Format, pick exFAT as the file system, then press Start. This erases everything on the drive."
    } else if cfg!(target_os = "macos") {
        "To reformat it on a Mac: open Disk Utility, choose View, then Show All Devices, select the drive, press Erase, pick ExFAT as the format and Master Boot Record as the scheme, then press Erase. This erases everything on the drive."
    } else {
        "To reformat it on Linux: open Disks, select the drive, choose Format Partition, pick Other, then exFAT. This erases everything on the drive."
    }
}

/// Why a drive can't take Prep Stick.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// FAT32 can't hold files over 4 GiB.
    #[error("the drive is FAT32")]
    Fat32,
    /// Not exFAT, NTFS or APFS.
    #[error("the drive is {0}")]
    Filesystem(String),
    /// Prep Stick is already on it: the launcher on it updates it.
    #[error("the drive already holds Prep Stick {0}")]
    AlreadyStick(String),
    /// Files other than the ones the OS makes. A few of their names.
    #[error("the drive is not empty ({})", .0.join(", "))]
    NotEmpty(Vec<String>),
    /// Smaller than the release's `min_stick_bytes`.
    #[error("the drive holds {total} bytes; the release needs {min}")]
    TooSmall { min: u64, total: u64 },
    /// An add-on file, or a release without the launchers and `README.txt`.
    #[error("not a full release: {0}")]
    NotFull(String),
}

impl Refusal {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Fat32 => "fat32",
            Self::Filesystem(_) => "filesystem",
            Self::AlreadyStick(_) => "already_stick",
            Self::NotEmpty(_) => "not_empty",
            Self::TooSmall { .. } => "too_small",
            Self::NotFull(_) => "not_full",
        }
    }

    /// The sentence shown to the user.
    pub fn user_message(&self) -> String {
        match self {
            Self::Fat32 => format!(
                "This drive is FAT32, which can't hold files over 4 GB. Reformat it as exFAT first. {}",
                reformat_steps()
            ),
            Self::Filesystem(fs) => format!(
                "This drive is {fs}. Prep Stick installs onto exFAT, NTFS or APFS. Reformat it as exFAT first. {}",
                reformat_steps()
            ),
            Self::AlreadyStick(v) => format!(
                "This drive already holds Prep Stick{}. To update it, put the update file on it and start Prep Stick from the drive.",
                if v.is_empty() { String::new() } else { format!(" {v}") }
            ),
            Self::NotEmpty(names) => format!(
                "This drive has other files on it ({}). Prep Stick installs only onto an empty drive. Copy those files somewhere else and erase the drive, or use another one.",
                names.join(", ")
            ),
            Self::TooSmall { min, total } => format!(
                "This drive holds {}. This version of Prep Stick needs at least {}.",
                fmt_bytes(*total),
                fmt_bytes(*min)
            ),
            Self::NotFull(_) => "This file isn't a full Prep Stick release. Download the full Prep Stick file from your download link.".into(),
        }
    }
}

/// Up to five names at `root` that the OS did not make, sorted. Empty for an empty
/// drive, and for one that holds only an install that stopped: `.update/`, an empty
/// `data/`, and the top-level names its journal's renames write, with no `VERSION` yet.
/// Anything else (the buyer's own files, a `data/` with chats in it) counts.
pub fn stray_entries(root: &Path) -> io::Result<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(root)?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !os_made(n))
        .collect();
    names.sort();
    if names.iter().any(|n| n == UPDATE_DIR) && !root.join("VERSION").exists() {
        let ours: BTreeSet<String> = journal::read(root)
            .ok()
            .flatten()
            .filter(|j| j.from.is_none())
            .map(|j| {
                j.steps
                    .iter()
                    .filter_map(|s| s.to.split('/').next().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let empty_dir = |n: &str| fs::read_dir(root.join(n)).is_ok_and(|mut d| d.next().is_none());
        names.retain(|n| n != UPDATE_DIR && !ours.contains(n) && !(n == "data" && empty_dir(n)));
    }
    names.truncate(5);
    Ok(names)
}

/// An install from another full file stopped on this drive (no `VERSION`, a journal for
/// a different body): delete what it put in place and its `.update/` folder, so the new
/// file installs from the start. The drive passed [`check_target`], so it holds nothing
/// but that install. Without this the new file's run would refuse the drive forever.
pub fn clear_other_install(root: &Path, header: &Header) -> Result<(), ApplyError> {
    if root.join("VERSION").exists() {
        return Ok(());
    }
    let Some(j) = journal::read(root)? else {
        return Ok(());
    };
    if j.body_sha256 == header.body_sha256 || j.from.is_some() {
        return Ok(());
    }
    tracing::info!(
        to = j.to,
        "clearing an install from another file that stopped"
    );
    for s in &j.steps {
        journal::remove_and_prune(root, &root.join(&s.to))?;
    }
    fs::remove_dir_all(root.join(UPDATE_DIR))?;
    Ok(())
}

/// Check a drive for an install of the release in `header`, from its header alone (no
/// key needed, nothing read from the body). `Ok` carries a note for NTFS and APFS.
pub fn check_target(
    root: &Path,
    info: &VolumeInfo,
    header: &Header,
) -> Result<Option<String>, Refusal> {
    if header.kind != Kind::Full {
        return Err(Refusal::NotFull(format!("kind {}", header.kind.as_str())));
    }
    if let Ok(text) = fs::read_to_string(root.join("VERSION")) {
        let v = text.lines().next().unwrap_or("").trim().to_string();
        return Err(Refusal::AlreadyStick(v));
    }
    // A stick from before VERSION existed. During an install that stopped, the manifest
    // can be in place before VERSION, with `.update/` still there.
    if root.join("models/manifest.json").is_file() && !root.join(UPDATE_DIR).exists() {
        return Err(Refusal::AlreadyStick(String::new()));
    }
    let note = match &info.fs {
        FsKind::ExFat => None,
        FsKind::Fat32 => return Err(Refusal::Fat32),
        fs @ (FsKind::Ntfs | FsKind::Apfs) => fs.note(),
        other => return Err(Refusal::Filesystem(other.label())),
    };
    if info.total < header.min_stick_bytes {
        return Err(Refusal::TooSmall {
            min: header.min_stick_bytes,
            total: info.total,
        });
    }
    let stray = stray_entries(root).map_err(|e| Refusal::NotEmpty(vec![e.to_string()]))?;
    if !stray.is_empty() {
        return Err(Refusal::NotEmpty(stray));
    }
    Ok(note)
}

/// The release has what a stick needs at its root to start: `README.txt` and at least
/// one launcher.
pub fn check_release(release: &Release) -> Result<(), Refusal> {
    let has = |p: &str| {
        release
            .files()
            .any(|(_, f)| f.path == p || f.path.starts_with(&format!("{p}/")))
    };
    if !has("README.txt") {
        return Err(Refusal::NotFull("no README.txt".into()));
    }
    if !ROOT_LAUNCHERS.iter().any(|l| has(l)) {
        return Err(Refusal::NotFull("no launcher at the root".into()));
    }
    Ok(())
}

/// True for the stick files that are programs: the launchers and the engines. Update
/// files store every file without its mode (the tar entries are 0644), and exFAT has no
/// modes at all, but on APFS, NTFS under Linux, and ext4 a program needs its executable
/// bit. Matches what `scripts/make-stick.sh` marks executable.
pub fn is_program(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let name = parts.last().copied().unwrap_or("");
    if name.ends_with(".sh") || name.ends_with(".AppImage") || name.ends_with(".command") {
        return true;
    }
    if matches!(
        name,
        "prepstick" | "llama-server" | "llama-bench" | "whisper-server"
    ) {
        return true;
    }
    // Everything in a macOS bundle's MacOS folder: the launcher and its engine.
    parts
        .windows(3)
        .any(|w| w[0].ends_with(".app") && w[1] == "Contents" && w[2] == "MacOS")
        && parts.len() > 3
}

/// Set the executable bit on the file at `path`, when it is missing. Errors are logged,
/// not returned: exFAT ignores modes, and a stick whose modes can't change still works
/// where it matters (exFAT on every OS; `start-linux.sh` copies its program off the
/// stick).
pub fn mark_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let Ok(m) = fs::metadata(path) else { return };
        let mode = m.permissions().mode();
        if mode & 0o111 == 0o111 {
            return;
        }
        if let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o755)) {
            tracing::debug!("could not mark {} executable: {e}", path.display());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Set the executable bit on every program of `release` under `root`. The staged copies
/// already have it (set in extract, kept by the rename); this is a second pass.
pub fn mark_programs(root: &Path, release: &Release) {
    for (_, f) in release.files().filter(|(_, f)| is_program(&f.path)) {
        mark_executable(&root.join(&f.path));
    }
}

/// Why an install did not happen.
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error(transparent)]
    Apply(#[from] ApplyError),
}

impl InstallError {
    pub fn user_message(&self) -> String {
        match self {
            Self::Refused(r) => r.user_message(),
            Self::Apply(e) => e.user_message(),
        }
    }
}

/// Install the full update `file` onto the empty drive at `root`: check the drive, then
/// prepare, plan and run through the apply engine (an install that stopped is picked up
/// again). `choices` may leave optional components out.
pub fn install(
    file: &Path,
    root: &Path,
    keys: &Keys,
    volume: &dyn Volume,
    choices: &Choices,
    hooks: &Hooks,
    progress: &ProgressFn,
) -> Result<Outcome, InstallError> {
    let opened = prepstick_update::UpdateFile::open(file).map_err(ApplyError::from)?;
    let info = volume.info(root).map_err(ApplyError::from)?;
    check_target(root, &info, &opened.header)?;
    clear_other_install(root, &opened.header)?;
    let p = prepare(file, root, keys, progress)?;
    if p.mode != Mode::Install {
        return Err(Refusal::NotFull(format!("mode {:?}", p.mode)).into());
    }
    check_release(&p.release)?;
    let plan = p.plan(choices, volume).map_err(ApplyError::from)?;
    Ok(p.run(&plan, choices, volume, hooks, progress)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_the_launchers_and_engines() {
        for p in [
            "start-linux.sh",
            "bin/linux-x64/prepstick",
            "bin/linux-x64/Prep_Stick.AppImage",
            "bin/linux-x64/engine-cpu-avx2/llama-server",
            "bin/linux-x64/engine-speech/whisper-server",
            "Prep Stick.app/Contents/MacOS/prepstick",
            "Prep Stick.app/Contents/MacOS/engine-metal/llama-server",
            "Prep Stick.app/Contents/MacOS/engine-metal/libggml.dylib",
        ] {
            assert!(is_program(p), "{p}");
        }
        for p in [
            "README.txt",
            "Start Prep Stick.exe",
            "bin/linux-x64/VERSION",
            "bin/linux-x64/engine-cpu-avx2/libgomp.so.1",
            "Prep Stick.app/Contents/Info.plist",
            "Prep Stick.app/Contents/MacOS",
            "models/qwen.gguf",
            "library/index/essentials.sqlite",
        ] {
            assert!(!is_program(p), "{p}");
        }
    }

    #[test]
    fn os_files_do_not_count() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        for d in [".fseventsd", ".Spotlight-V100", "System Volume Information"] {
            fs::create_dir_all(r.join(d)).unwrap();
        }
        fs::write(r.join("._x"), b"").unwrap();
        fs::write(r.join(".DS_Store"), b"").unwrap();
        assert!(stray_entries(r).unwrap().is_empty());
        fs::write(r.join("holiday.jpg"), b"x").unwrap();
        assert_eq!(stray_entries(r).unwrap(), vec!["holiday.jpg".to_string()]);
    }

    fn stopped_journal(r: &Path, to: &[&str]) {
        let j = journal::Journal {
            format: journal::JOURNAL_FORMAT,
            from: None,
            to: "1.2.0".into(),
            kind: "full".into(),
            update_file: None,
            body_sha256: "00".into(),
            staging_complete: true,
            in_place: false,
            backup: None,
            leave_out: vec![],
            steps: to
                .iter()
                .map(|t| journal::Step {
                    to: (*t).into(),
                    bytes: 1,
                })
                .collect(),
            done: 0,
            committed: false,
            cleanup: vec![],
            delete_update_file: false,
        };
        journal::write(r, &j).unwrap();
    }

    #[test]
    fn an_install_that_stopped_is_not_stray() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        fs::create_dir_all(r.join(".update/staging")).unwrap();
        assert!(stray_entries(r).unwrap().is_empty());
        stopped_journal(r, &["models/manifest.json", "README.txt"]);
        fs::create_dir_all(r.join("models")).unwrap();
        fs::write(r.join("README.txt"), b"x").unwrap();
        fs::create_dir_all(r.join("data")).unwrap();
        assert!(stray_entries(r).unwrap().is_empty());
        fs::write(r.join("VERSION"), "1.0.0\n").unwrap();
        assert!(!stray_entries(r).unwrap().is_empty());
    }

    #[test]
    fn own_files_beside_a_stopped_install_are_stray() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        fs::create_dir_all(r.join(".update/staging")).unwrap();
        fs::write(r.join("holiday.jpg"), b"x").unwrap();
        assert_eq!(stray_entries(r).unwrap(), vec!["holiday.jpg".to_string()]);
        // A stick from before VERSION, partway through an update: data/ holds chats.
        fs::remove_file(r.join("holiday.jpg")).unwrap();
        fs::create_dir_all(r.join("data")).unwrap();
        fs::write(r.join("data/chats.sqlite"), b"x").unwrap();
        assert_eq!(stray_entries(r).unwrap(), vec!["data".to_string()]);
    }

    #[test]
    fn messages_are_plain() {
        for r in [
            Refusal::Fat32,
            Refusal::Filesystem("ext4".into()),
            Refusal::AlreadyStick("1.0.0".into()),
            Refusal::NotEmpty(vec!["a".into()]),
            Refusal::TooSmall {
                min: 64_000_000_000,
                total: 32_000_000_000,
            },
            Refusal::NotFull(String::new()),
        ] {
            let m = r.user_message();
            assert!(!m.contains('\u{2014}') && !m.contains('\u{2013}'), "{m}");
        }
        assert!(Refusal::Fat32.user_message().contains("exFAT"));
        assert!(Refusal::Fat32.user_message().contains("erases"));
    }
}
