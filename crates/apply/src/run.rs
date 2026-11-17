//! Run: back up, extract with hash checks, journal, commit, clean up. And resume.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Read, Write as _};
use std::path::{Path, PathBuf};

use prepstick_common::release::{
    AddonCompat, Component, RELEASE_FILE, RELEASE_SCHEMA, Release, write_sums,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::backup;
use crate::error::ApplyError;
use crate::hooks::{FailPoint, Hooks};
use crate::install::{is_program, mark_executable};
use crate::journal::{self, JOURNAL_FORMAT, Journal, STAGING_DIR, Step};
use crate::plan::{BackupChoice, Choices, Plan, SpaceCase, Write};
use crate::prepare::{Counting, Mode, Prepared, entry_path, sha256_file, tar_err};
use crate::volume::{Volume, is_disk_full};
use crate::{Phase, Progress, ProgressFn, UPDATE_DIR_BYTES};

/// The empty file that tells macOS to keep no change log on the stick (`make-stick.sh`
/// writes it too). An install writes it with the files the launcher makes itself.
const FSEVENTS_NO_LOG: &str = ".fseventsd/no_log";

/// An add-on on the stick that this release does not list as compatible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AddonNotice {
    pub component: String,
    pub title: String,
    /// Its version on the stick.
    pub have: String,
    pub download: Option<String>,
    /// True: it stops working until replaced. False: it keeps working until replaced.
    pub must_replace: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub version: String,
    pub mode: Mode,
    pub backup: Option<PathBuf>,
    pub written: usize,
    /// The update file was on the stick and is deleted.
    pub deleted_update_file: bool,
    pub addons_out_of_date: Vec<AddonNotice>,
}

fn disk_full() -> io::Error {
    io::Error::new(io::ErrorKind::StorageFull, "disk full (test)")
}

impl Prepared {
    /// Apply `plan`. On "disk full" or a lack of room it stops with what is staged kept,
    /// so a new plan and run go on from there.
    pub fn run(
        &self,
        plan: &Plan,
        choices: &Choices,
        volume: &dyn Volume,
        hooks: &Hooks,
        progress: &ProgressFn,
    ) -> Result<Outcome, ApplyError> {
        let root = &self.root;
        let left = journal::read(root)?;
        if let Some(j) = &left {
            if j.body_sha256 != self.header.body_sha256 {
                // Another file's update is half done: that file finishes it.
                return Err(ApplyError::Damaged(format!(
                    "an earlier update to {} is not finished",
                    j.to
                )));
            }
            if j.staging_complete {
                // This file's commit stopped (an I/O error, a full disk): finish it.
                return self.finish(j.clone(), hooks, progress);
            }
        }
        let resuming_in_place = left.as_ref().is_some_and(|j| j.in_place);
        match plan.case {
            SpaceCase::TooSmall => {
                return Err(ApplyError::TooSmall {
                    min: plan.min_stick_bytes,
                    total: plan.total,
                });
            }
            SpaceCase::NotEnough => {
                return Err(ApplyError::NoRoom {
                    missing: plan.missing,
                });
            }
            SpaceCase::AfterDeleting if !choices.agree_in_place && !resuming_in_place => {
                return Err(ApplyError::InPlaceNotAgreed);
            }
            _ => {}
        }
        if !plan.fs_blocked_required.is_empty() {
            return Err(ApplyError::Filesystem {
                fs: plan.fs.clone(),
                components: plan.fs_blocked_required.clone(),
            });
        }
        if let Some(o) = plan.optional.iter().find(|o| o.fs_blocked && !o.left_out) {
            return Err(ApplyError::MustLeaveOut {
                fs: plan.fs.clone(),
                component: o.title.clone(),
            });
        }

        // Back up data/, unless a run that stopped already did for this file.
        let from = self.stick.version.clone().unwrap_or_else(|| "none".into());
        let to = self.release.version.clone();
        let made = self.backup_made();
        let backup = match (made, &choices.backup) {
            (Some(b), _) => Some(b),
            (None, BackupChoice::Skip) => None,
            (None, BackupChoice::Stick) => backup::back_up(
                &root.join("data"),
                &root.join("backups"),
                &from,
                &to,
                progress,
            )
            .map_err(|e| {
                if is_disk_full(&e) {
                    ApplyError::OutOfSpace {
                        needed: plan.backup_bytes,
                        free: volume.info(root).map_or(0, |v| v.free),
                    }
                } else {
                    ApplyError::Backup(e)
                }
            })?,
            (None, BackupChoice::Folder(dir)) => {
                backup::back_up(&root.join("data"), dir, &from, &to, progress)
                    .map_err(ApplyError::Backup)?
            }
        };
        if let Some(b) = &backup {
            backup::record_made(root, &self.header.body_sha256, b)?;
        }
        hooks.hit(FailPoint::AfterBackup)?;

        // Left-out components go first: the user chose to free that room.
        for p in &plan.deletes_now {
            journal::remove_and_prune(root, &root.join(p))?;
        }

        let staging = root.join(STAGING_DIR);
        fs::create_dir_all(&staging)?;
        prune_staging(&staging, plan);

        let in_place = plan.writes.iter().any(|w| w.in_place);
        let mut j = Journal {
            format: JOURNAL_FORMAT,
            from: self.stick.version.clone(),
            to: to.clone(),
            kind: self.release.kind.clone(),
            update_file: Some(self.file.to_string_lossy().into_owned()),
            body_sha256: self.header.body_sha256.clone(),
            staging_complete: false,
            in_place: in_place || resuming_in_place,
            backup: backup.as_ref().map(|b| b.to_string_lossy().into_owned()),
            leave_out: choices.leave_out.iter().cloned().collect(),
            steps: Vec::new(),
            done: 0,
            committed: false,
            cleanup: plan.deletes_after.clone(),
            delete_update_file: self.file_on_stick,
        };
        if in_place {
            // From here the stick is part old, part new: the journal must exist first.
            journal::write(root, &j)?;
            for p in &plan.deletes_after {
                journal::remove_and_prune(root, &root.join(p))?;
            }
        }

        self.extract(plan, volume, hooks, progress)?;

        // The files the launcher writes itself.
        let new_release = self.stick_release(plan);
        let release_json = new_release.to_json();
        let mut generated: Vec<(String, Vec<u8>)> = Vec::new();
        if self.mode != Mode::Addon {
            generated.push((
                "VERSION".into(),
                format!("{}\n{}\n", self.release.version, self.release.built).into_bytes(),
            ));
        }
        generated.push((RELEASE_FILE.into(), release_json.into_bytes()));
        let sums = self.new_sums(plan, &new_release, &generated);
        generated.push(("SHA256SUMS".into(), write_sums(&sums).into_bytes()));
        for (p, bytes) in &generated {
            journal::write_atomic(&staging.join(p), bytes)?;
        }

        let mut steps: Vec<Step> = plan
            .writes
            .iter()
            .filter(|w| !w.in_place)
            .map(|w| Step {
                to: w.path.clone(),
                bytes: w.bytes,
            })
            .chain(generated.iter().map(|(p, b)| Step {
                to: p.clone(),
                bytes: b.len() as u64,
            }))
            .collect();
        steps.sort_by_key(|s| journal::rank(&s.to));
        j.steps = steps;
        j.staging_complete = true;
        hooks.hit(FailPoint::BeforeJournal)?;
        journal::write(root, &j)?;
        journal::commit(root, &mut j, hooks, progress)?;
        after_commit(root, self.mode == Mode::Install);
        progress(Progress::new(Phase::Done, 1, 1));

        Ok(Outcome {
            version: to,
            mode: self.mode,
            backup,
            written: plan.writes.len(),
            deleted_update_file: self.file_on_stick && !self.file.exists(),
            addons_out_of_date: self.addon_notices(&new_release),
        })
    }

    /// The `data/` backup a stopped run already made for this file, if it is still there.
    pub fn backup_made(&self) -> Option<PathBuf> {
        let body = &self.header.body_sha256;
        journal::read(&self.root)
            .ok()
            .flatten()
            .filter(|j| &j.body_sha256 == body)
            .and_then(|j| j.backup)
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(|| backup::made_for(&self.root, body))
    }

    /// Finish this file's commit from a journal with every file staged.
    fn finish(
        &self,
        mut j: Journal,
        hooks: &Hooks,
        progress: &ProgressFn,
    ) -> Result<Outcome, ApplyError> {
        journal::commit(&self.root, &mut j, hooks, progress)?;
        after_commit(&self.root, j.from.is_none());
        progress(Progress::new(Phase::Done, 1, 1));
        let new_release = fs::read(self.root.join(RELEASE_FILE))
            .ok()
            .and_then(|b| Release::parse(&b).ok());
        Ok(Outcome {
            version: j.to.clone(),
            mode: self.mode,
            backup: j.backup.map(PathBuf::from),
            written: j.steps.len(),
            deleted_update_file: j.delete_update_file && !self.file.exists(),
            addons_out_of_date: new_release
                .map(|r| self.addon_notices(&r))
                .unwrap_or_default(),
        })
    }

    fn extract(
        &self,
        plan: &Plan,
        volume: &dyn Volume,
        hooks: &Hooks,
        progress: &ProgressFn,
    ) -> Result<(), ApplyError> {
        let root = &self.root;
        let staging = root.join(STAGING_DIR);
        let writes: HashMap<&str, &Write> =
            plan.writes.iter().map(|w| (w.path.as_str(), w)).collect();
        let info = volume.info(root)?;
        let mut remaining: u64 = plan
            .writes
            .iter()
            .filter(|w| !w.staged)
            .map(|w| info.on_disk(w.bytes))
            .sum();
        let body = self.verified.body(&self.key)?;
        let counting = Counting::new(body, self.header.plain_bytes, Phase::Extracting, progress);
        let mut ar = tar::Archive::new(counting);
        let mut seen = HashSet::new();
        let mut extracted = 0usize;
        let mut written_this_run = 0u64;
        let mut buf = vec![0u8; 1024 * 1024];
        for e in ar.entries().map_err(tar_err)? {
            let mut e = e.map_err(tar_err)?;
            let path = entry_path(&e)?;
            let Some(w) = writes.get(path.as_str()) else {
                continue;
            };
            seen.insert(path.clone());
            let staged = staging.join(&path);
            let dest = root.join(&path);
            let on_disk = info.on_disk(w.bytes);
            if staged.is_file()
                && fs::metadata(&staged).map(|m| m.len()).ok() == Some(w.bytes)
                && sha256_file(&staged, &mut |_| {})? == w.sha256
            {
                // Checked in an earlier run that stopped.
                if is_program(&path) {
                    mark_executable(&staged);
                }
                if w.in_place {
                    journal::rename_into_place(root, &staged, &dest)?;
                }
                remaining = remaining.saturating_sub(on_disk);
                continue;
            }
            if w.in_place {
                // Case 2: free the old copy before writing the new one.
                journal::remove_and_prune(root, &dest)?;
            }
            let free = volume.info(root)?.free;
            if free < on_disk + UPDATE_DIR_BYTES {
                return Err(ApplyError::OutOfSpace {
                    needed: remaining + UPDATE_DIR_BYTES,
                    free,
                });
            }
            if let Some(dir) = staged.parent() {
                fs::create_dir_all(dir)?;
            }
            let result = (|| -> Result<(), ApplyError> {
                let mut out = File::create(&staged)?;
                let mut h = Sha256::new();
                let mut n = 0u64;
                loop {
                    let k = e.read(&mut buf).map_err(tar_err)?;
                    if k == 0 {
                        break;
                    }
                    if hooks
                        .disk_full_after
                        .is_some_and(|limit| written_this_run + k as u64 > limit)
                    {
                        return Err(disk_full().into());
                    }
                    out.write_all(&buf[..k])?;
                    h.update(&buf[..k]);
                    n += k as u64;
                    written_this_run += k as u64;
                }
                out.sync_all()?;
                if n != w.bytes || hex::encode(h.finalize()) != w.sha256 {
                    return Err(ApplyError::Damaged(format!(
                        "{path} does not match release.json"
                    )));
                }
                Ok(())
            })();
            if let Err(err) = result {
                let _ = fs::remove_file(&staged);
                return Err(match err {
                    ApplyError::Io(io) if is_disk_full(&io) => ApplyError::OutOfSpace {
                        needed: remaining + UPDATE_DIR_BYTES,
                        free: volume.info(root).map_or(0, |v| v.free),
                    },
                    other => other,
                });
            }
            // Update files carry no modes; the rename keeps this one, so a program is
            // executable the moment it is in place.
            if is_program(&path) {
                mark_executable(&staged);
            }
            if w.in_place {
                journal::rename_into_place(root, &staged, &dest)?;
            }
            remaining = remaining.saturating_sub(on_disk);
            extracted += 1;
            progress(
                Progress::new(
                    Phase::Extracting,
                    extracted as u64,
                    plan.writes.len() as u64,
                )
                .file(&path),
            );
            hooks.hit(FailPoint::AfterExtracted(extracted))?;
        }
        ar.into_inner().inner.finish()?;
        if let Some(w) = plan.writes.iter().find(|w| !seen.contains(&w.path)) {
            return Err(ApplyError::Damaged(format!(
                "{} is not in the body",
                w.path
            )));
        }
        Ok(())
    }

    /// The `release.json` the stick holds after this update.
    fn stick_release(&self, plan: &Plan) -> Release {
        let leave: std::collections::BTreeSet<&str> = plan
            .optional
            .iter()
            .filter(|o| o.left_out)
            .map(|o| o.id.as_str())
            .collect();
        let incoming: Vec<Component> = self
            .release
            .components
            .iter()
            .filter(|c| !leave.contains(c.id.as_str()))
            .cloned()
            .collect();
        if self.mode == Mode::Addon {
            let mut r = self.stick.release.clone().unwrap_or_else(|| Release {
                schema: RELEASE_SCHEMA,
                kind: "full".into(),
                version: self
                    .stick
                    .version
                    .clone()
                    .unwrap_or_else(|| self.release.version.clone()),
                built: self
                    .stick
                    .built
                    .clone()
                    .unwrap_or_else(|| self.release.built.clone()),
                min_stick_bytes: 0,
                components: Vec::new(),
                remove: Vec::new(),
                model_replacements: BTreeMap::new(),
                addons: Vec::new(),
                filesystem_features: Vec::new(),
                extra: Default::default(),
            });
            r.components
                .retain(|c| self.release.component(&c.id).is_none());
            r.components.extend(incoming);
            return r;
        }
        let mut r = self.release.clone();
        r.components = incoming;
        r.components.extend(plan.keep_components.iter().cloned());
        r
    }

    fn new_sums(
        &self,
        plan: &Plan,
        new_release: &Release,
        generated: &[(String, Vec<u8>)],
    ) -> BTreeMap<String, String> {
        let mut sums = self.stick.sums.clone();
        for p in plan.deletes_now.iter().chain(&plan.deletes_after) {
            sums.remove(p);
        }
        // Files of components that are gone from the stick's release.
        if let Some(old) = &self.stick.release {
            for c in &old.components {
                if new_release.component(&c.id).is_none() {
                    for f in &c.files {
                        if !self.root.join(&f.path).is_file() || plan.deletes_now.contains(&f.path)
                        {
                            sums.remove(&f.path);
                        }
                    }
                }
            }
        }
        for (_, f) in new_release.files() {
            sums.insert(f.path.clone(), f.sha256.clone());
        }
        for (p, bytes) in generated {
            sums.insert(p.clone(), hex::encode(Sha256::digest(bytes)));
        }
        sums.remove("SHA256SUMS");
        // macOS metadata files on exFAT and its .fseventsd folder, as scripts/stick-sums.sh
        // skips them.
        sums.retain(|p, _| {
            let name = p.rsplit('/').next().unwrap_or(p);
            !name.starts_with("._") && name != ".DS_Store" && !p.starts_with(".fseventsd/")
        });
        sums
    }

    fn addon_notices(&self, new_release: &Release) -> Vec<AddonNotice> {
        if self.mode == Mode::Addon {
            return Vec::new();
        }
        new_release
            .components
            .iter()
            .filter(|c| self.release.component(&c.id).is_none())
            .filter_map(|c| addon_notice(c, &self.release.addons))
            .collect()
    }
}

/// `c` as an out-of-date add-on, when `compat` names its component and not its version.
fn addon_notice(c: &Component, compat: &[AddonCompat]) -> Option<AddonNotice> {
    let a = compat.iter().find(|a| a.component == c.id)?;
    let have = c.version.clone().unwrap_or_else(|| "unknown".into());
    (!a.versions.contains(&have)).then(|| AddonNotice {
        component: c.id.clone(),
        title: c.title().to_string(),
        have,
        download: a.download.clone(),
        must_replace: a.must_replace,
    })
}

/// The add-ons on the stick at `root` that its `release.json` (the release last applied,
/// with the add-ons merged in) does not list as compatible. Empty without a
/// `release.json`. The Update screen lists these at start.
pub fn stick_addons_out_of_date(root: &Path) -> Vec<AddonNotice> {
    let Some(r) = fs::read(root.join(RELEASE_FILE))
        .ok()
        .and_then(|b| Release::parse(&b).ok())
    else {
        return Vec::new();
    };
    // A compat entry names an add-on, never a component of the release itself, so every
    // component it matches came from an add-on file.
    r.components
        .iter()
        .filter(|c| !c.required)
        .filter_map(|c| addon_notice(c, &r.addons))
        .collect()
}

/// Staged files under `staging` that `plan` does not write (left from an older attempt),
/// with their sizes.
pub(crate) fn unused_staged(staging: &Path, writes: &[Write]) -> Vec<(PathBuf, u64)> {
    let keep: HashSet<PathBuf> = writes.iter().map(|w| staging.join(&w.path)).collect();
    let mut out = Vec::new();
    let mut stack = vec![staging.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(p),
                Ok(_) if !keep.contains(&p) => {
                    let n = e.metadata().map_or(0, |m| m.len());
                    out.push((p, n));
                }
                _ => {}
            }
        }
    }
    out
}

/// Remove staged files the plan does not use (left from an older attempt).
fn prune_staging(staging: &Path, plan: &Plan) {
    for (p, _) in unused_staged(staging, &plan.writes) {
        let _ = fs::remove_file(&p);
    }
}

/// After a commit: the programs are marked executable, a model id saved in settings that
/// a release replaced points at its replacement, and an installed stick gets its empty
/// `data/` folder.
/// The empty marker make-stick.sh writes so macOS keeps no change log on the stick, best
/// effort: macOS may own `.fseventsd` (root, mode 0700) on a drive that does not ignore
/// ownership. It is an OS folder, so no release or SHA256SUMS lists it, and it is not a
/// commit step, so a drive where it cannot be written still finishes its install.
fn write_fsevents_marker(root: &Path) {
    let marker = root.join(FSEVENTS_NO_LOG);
    if marker.is_file() {
        return;
    }
    let made = marker
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::File::create(&marker).map(drop));
    if let Err(e) = made {
        tracing::warn!("could not write {FSEVENTS_NO_LOG}: {e}");
    }
}

fn after_commit(root: &Path, install: bool) {
    if install && let Err(e) = fs::create_dir_all(root.join("data")) {
        tracing::warn!("could not make data/: {e}");
    }
    if install {
        write_fsevents_marker(root);
    }
    let Some(release) = fs::read(root.join(RELEASE_FILE))
        .ok()
        .and_then(|b| Release::parse(&b).ok())
    else {
        return;
    };
    // Update files carry no file modes: a second pass over the launchers and engines.
    crate::install::mark_programs(root, &release);
    let settings = root.join("data/settings.json");
    let Ok(text) = fs::read(&settings) else {
        return;
    };
    let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(&text) else {
        return;
    };
    let Some(id) = v
        .get("model_id")
        .and_then(|m| m.as_str())
        .map(str::to_string)
    else {
        return;
    };
    let new = release.replacement_for(&id).to_string();
    if new != id {
        v["model_id"] = serde_json::Value::String(new.clone());
        let mut out = serde_json::to_vec_pretty(&v).expect("json");
        out.push(b'\n');
        match journal::write_atomic(&settings, &out) {
            Ok(()) => tracing::info!("saved model {id} is now {new}"),
            Err(e) => tracing::warn!("could not update the saved model: {e}"),
        }
    }
}

/// Finish an update a stop left behind, from the staged files. `Ok(None)` when there is
/// no journal; [`ApplyError::NeedsFile`] when staging was incomplete.
pub fn resume(
    root: &Path,
    hooks: &Hooks,
    progress: &ProgressFn,
) -> Result<Option<Journal>, ApplyError> {
    let Some(mut j) = journal::read(root)? else {
        return Ok(None);
    };
    if !j.staging_complete {
        return Err(ApplyError::NeedsFile);
    }
    journal::commit(root, &mut j, hooks, progress)?;
    after_commit(root, j.from.is_none());
    Ok(Some(j))
}
