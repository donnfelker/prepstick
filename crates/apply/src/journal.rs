//! `.update/journal.json` and the commit.
//!
//! The commit is a list of renames from `.update/staging/` into place, in a fixed order
//! (data files, engines, launchers, `models/manifest.json`, `release.json`, `SHA256SUMS`,
//! `VERSION`), each marked done in the journal as it lands. Any launcher that reads
//! journal format 1 can finish it from the staged files, which were checked when they
//! were written, so a resumed commit needs neither the update file nor the internet.
//! Then the cleanup deletes the files in `remove`, staging, the update file if it was on
//! the stick, and last the journal.
//!
//! Journal format 1 ([`Journal`], fields in `docs/update-file-format.md`, "The update
//! journal") is frozen, unlike the rest of this crate: never rename, retype or drop a
//! field. A change needs a higher [`JOURNAL_FORMAT`] that keeps `format`, `body_sha256`
//! and `update_file` with their meanings, and a decision record
//! (`docs/decisions/2026-11-16-journal-format-frozen.md`).

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::ApplyError;
use crate::hooks::{FailPoint, Hooks};
use crate::{Phase, Progress, ProgressFn};

/// The journal format this build reads and writes.
pub const JOURNAL_FORMAT: u32 = 1;
pub const UPDATE_DIR: &str = ".update";
pub const STAGING_DIR: &str = ".update/staging";
/// Old files moved aside when the OS won't replace them in one rename (a running
/// launcher on Windows). Deleted at cleanup, or at the next start.
pub const OLD_DIR: &str = ".update/old";
pub const JOURNAL_FILE: &str = ".update/journal.json";

/// One rename: `.update/staging/<to>` to `<to>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// Path on the stick, relative to the root.
    pub to: String,
    pub bytes: u64,
}

impl Step {
    pub fn staged(&self, root: &Path) -> PathBuf {
        root.join(STAGING_DIR).join(&self.to)
    }
}

/// `.update/journal.json`, format 1: frozen (see the module docs). Never rename,
/// retype or drop a field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    pub format: u32,
    /// Version before the update (`None` on an empty stick).
    pub from: Option<String>,
    pub to: String,
    /// `full` or `addon`.
    pub kind: String,
    /// The update file, as given to `--apply` (needed only when `staging_complete` is false).
    pub update_file: Option<String>,
    /// The file's signed `body_sha256`, to find it again by content.
    pub body_sha256: String,
    /// True once every changed file is staged and checked: the commit can finish
    /// without the update file.
    pub staging_complete: bool,
    /// Case 2: old files were deleted before their new copies were written.
    pub in_place: bool,
    /// Where the `data/` backup went, if one was made.
    #[serde(default)]
    pub backup: Option<String>,
    /// Optional components the user left out.
    #[serde(default)]
    pub leave_out: Vec<String>,
    /// Renames, in commit order.
    pub steps: Vec<Step>,
    /// `steps[..done]` are in place.
    pub done: usize,
    /// Every step is in place; only the cleanup is left.
    pub committed: bool,
    /// Paths deleted at cleanup (`remove`, files of left-out components).
    pub cleanup: Vec<String>,
    /// Delete the update file at cleanup (it is on the stick).
    pub delete_update_file: bool,
}

/// What the start-up check finds.
#[derive(Debug)]
pub enum JournalState {
    None,
    /// The commit can be finished from the staged files.
    Resumable(Journal),
    /// Staging was incomplete: the update file is needed.
    NeedsFile(Journal),
    /// Unreadable, or from a later launcher.
    Unreadable(String),
}

pub fn journal_path(root: &Path) -> PathBuf {
    root.join(JOURNAL_FILE)
}

/// Read the journal, if any.
pub fn read(root: &Path) -> Result<Option<Journal>, ApplyError> {
    let path = journal_path(root);
    let text = match fs::read(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    #[derive(Deserialize)]
    struct Probe {
        format: Option<u32>,
    }
    let probe: Probe =
        serde_json::from_slice(&text).map_err(|e| ApplyError::Damaged(format!("journal: {e}")))?;
    match probe.format {
        Some(JOURNAL_FORMAT) => {}
        Some(f) if f > JOURNAL_FORMAT => return Err(ApplyError::NewerJournal(f)),
        _ => return Err(ApplyError::Damaged("journal has no format".into())),
    }
    serde_json::from_slice(&text)
        .map(Some)
        .map_err(|e| ApplyError::Damaged(format!("journal: {e}")))
}

pub fn state(root: &Path) -> JournalState {
    match read(root) {
        Ok(None) => JournalState::None,
        Ok(Some(j)) if j.staging_complete => JournalState::Resumable(j),
        Ok(Some(j)) => JournalState::NeedsFile(j),
        Err(e) => JournalState::Unreadable(e.to_string()),
    }
}

/// Write `contents` to `path` through a temp file, flushed, then renamed over.
pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(contents)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

pub fn write(root: &Path, j: &Journal) -> io::Result<()> {
    let mut s = serde_json::to_vec_pretty(j).expect("journal serializes");
    s.push(b'\n');
    write_atomic(&journal_path(root), &s)
}

/// Rename `from` to `to`, making parent folders. When the OS won't replace `to` (a
/// running program on Windows), move `to` aside into `.update/old/` first.
pub fn rename_into_place(root: &Path, from: &Path, to: &Path) -> Result<(), ApplyError> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    if to.is_dir() {
        return Err(ApplyError::InTheWay(to.display().to_string()));
    }
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(e) if to.exists() && e.kind() != io::ErrorKind::NotFound => {
            let mut n = 0u32;
            let aside = loop {
                let name = format!(
                    "{}-{n}",
                    to.file_name()
                        .map_or("file".into(), |s| s.to_string_lossy())
                );
                let p = root.join(OLD_DIR).join(name);
                if !p.exists() {
                    break p;
                }
                n += 1;
            };
            fs::create_dir_all(root.join(OLD_DIR))?;
            fs::rename(to, &aside)?;
            fs::rename(from, to)?;
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

/// Delete `path` and then any parent folders it leaves empty, up to `root`.
pub fn remove_and_prune(root: &Path, path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut dir = path.parent();
    while let Some(d) = dir {
        if d == root || !d.starts_with(root) {
            break;
        }
        // Fails (and stops) when the folder is not empty.
        if fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
    Ok(())
}

/// Finish the commit and the cleanup. Safe to call again after any interruption.
pub fn commit(
    root: &Path,
    j: &mut Journal,
    hooks: &Hooks,
    progress: &ProgressFn,
) -> Result<(), ApplyError> {
    let total = j.steps.len() as u64;
    while j.done < j.steps.len() {
        let i = j.done;
        let step = j.steps[i].clone();
        progress(Progress::new(Phase::Committing, i as u64, total).file(&step.to));
        hooks.hit(FailPoint::BeforeStep(i))?;
        let from = step.staged(root);
        let to = root.join(&step.to);
        if from.exists() {
            rename_into_place(root, &from, &to)?;
        } else if !fs::metadata(&to).is_ok_and(|m| m.is_file() && m.len() == step.bytes) {
            // Neither staged nor in place (a file of the new size): staging was lost
            // (someone deleted it, or antivirus took a staged file), and the old file, if
            // any, is still there.
            return Err(ApplyError::NeedsFile);
        }
        // Else: renamed already, and the journal was not updated before a stop.
        hooks.hit(FailPoint::AfterRename(i))?;
        j.done = i + 1;
        write(root, j)?;
    }
    if !j.committed {
        j.committed = true;
        write(root, j)?;
    }
    progress(Progress::new(Phase::CleaningUp, 0, 1));
    hooks.hit(FailPoint::Cleanup)?;
    for p in &j.cleanup {
        remove_and_prune(root, &root.join(p))?;
    }
    if j.delete_update_file
        && let Some(f) = &j.update_file
    {
        match fs::remove_file(f) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("could not delete the update file {f}: {e}"),
        }
    }
    clean_update_dir(root);
    crate::backup::forget_made(root);
    match fs::remove_file(journal_path(root)) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let _ = fs::remove_dir(root.join(UPDATE_DIR));
    progress(Progress::new(Phase::CleaningUp, 1, 1));
    Ok(())
}

/// Delete staging and moved-aside old files. A file the OS still holds (a running old
/// launcher on Windows) is left for the next start.
pub fn clean_update_dir(root: &Path) {
    for d in [STAGING_DIR, OLD_DIR] {
        let p = root.join(d);
        if p.exists()
            && let Err(e) = fs::remove_dir_all(&p)
        {
            tracing::warn!("could not delete {}: {e}", p.display());
        }
    }
}

/// [`rank`] of the launchers (and the per-OS start files).
pub const RANK_LAUNCHER: u8 = 4;

/// Commit rank: lower goes first. Data files, then engines, then launchers, then the
/// model manifest, `release.json`, `SHA256SUMS`, and `VERSION` last.
pub fn rank(path: &str) -> u8 {
    match path {
        "VERSION" => return 9,
        "SHA256SUMS" => return 8,
        "release.json" => return 7,
        "models/manifest.json" => return 6,
        _ => {}
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.iter().any(|p| p.starts_with("engine-")) {
        return 2;
    }
    let file = parts.last().copied().unwrap_or("");
    let launcher_file = matches!(
        file,
        "prepstick" | "prepstick.exe" | "Prep_Stick.AppImage" | "VERSION"
    );
    if parts.len() == 1 && (file.ends_with(".exe") || file.ends_with(".sh")) {
        return RANK_LAUNCHER;
    }
    if parts[0].ends_with(".app") || (parts[0] == "bin" && launcher_file) {
        return RANK_LAUNCHER;
    }
    if parts[0] == "bin" {
        // Other files beside the engines (libraries the engines load).
        return 2;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_order() {
        let mut paths = vec![
            "VERSION",
            "SHA256SUMS",
            "Start Prep Stick.exe",
            "models/manifest.json",
            "bin/linux-x64/engine-cpu/llama-server",
            "bin/linux-x64/prepstick",
            "Prep Stick.app/Contents/MacOS/prepstick",
            "Prep Stick.app/Contents/MacOS/engine-metal/llama-server",
            "release.json",
            "models/qwen.gguf",
            "library/index/essentials.sqlite",
            "maps/region.pmtiles",
            "start-linux.sh",
        ];
        paths.sort_by_key(|p| rank(p));
        assert_eq!(
            paths,
            vec![
                "models/qwen.gguf",
                "library/index/essentials.sqlite",
                "maps/region.pmtiles",
                "bin/linux-x64/engine-cpu/llama-server",
                "Prep Stick.app/Contents/MacOS/engine-metal/llama-server",
                "Start Prep Stick.exe",
                "bin/linux-x64/prepstick",
                "Prep Stick.app/Contents/MacOS/prepstick",
                "start-linux.sh",
                "models/manifest.json",
                "release.json",
                "SHA256SUMS",
                "VERSION",
            ]
        );
    }

    #[test]
    fn newer_journal_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(UPDATE_DIR)).unwrap();
        fs::write(journal_path(dir.path()), r#"{"format": 2}"#).unwrap();
        assert!(matches!(read(dir.path()), Err(ApplyError::NewerJournal(2))));
        assert!(matches!(state(dir.path()), JournalState::Unreadable(_)));
        fs::write(journal_path(dir.path()), "{}").unwrap();
        assert!(read(dir.path()).is_err());
    }

    #[test]
    fn prune_stops_at_non_empty_and_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::write(root.join("a/keep"), "x").unwrap();
        fs::write(root.join("a/b/f"), "x").unwrap();
        remove_and_prune(root, &root.join("a/b/f")).unwrap();
        assert!(!root.join("a/b").exists());
        assert!(root.join("a/keep").exists());
        remove_and_prune(root, &root.join("a/missing")).unwrap();
    }

    /// A step whose staged file is gone counts as renamed only when the file in place
    /// has the new size: else the old file is still there, and the update file is needed.
    #[test]
    fn lost_staged_file_with_the_old_file_in_place_needs_the_update_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join(STAGING_DIR)).unwrap();
        fs::write(root.join("engine.dll"), b"old").unwrap();
        let mut j = Journal {
            format: JOURNAL_FORMAT,
            from: Some("1.0.0".into()),
            to: "1.1.0".into(),
            kind: "full".into(),
            update_file: None,
            body_sha256: "00".into(),
            staging_complete: true,
            in_place: false,
            backup: None,
            leave_out: vec![],
            steps: vec![Step {
                to: "engine.dll".into(),
                bytes: 7,
            }],
            done: 0,
            committed: false,
            cleanup: vec![],
            delete_update_file: false,
        };
        write(root, &j).unwrap();
        let quiet: &ProgressFn = &|_| {};
        assert!(matches!(
            commit(root, &mut j, &Hooks::default(), quiet),
            Err(ApplyError::NeedsFile)
        ));
        assert_eq!(j.done, 0);
        // Renamed already (the new size in place): the commit goes on.
        fs::write(root.join("engine.dll"), b"new dll").unwrap();
        commit(root, &mut j, &Hooks::default(), quiet).unwrap();
        assert_eq!(j.done, 1);
        assert!(!journal_path(root).exists());
    }
}
