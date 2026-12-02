//! Plan: what to write and delete, and which of the four space cases applies.
//!
//! Space needed = the changed files (each rounded up to the volume's cluster size) +
//! the `data/` backup + `.update/` (1 MiB) + a margin of 512 MiB or 1% of the stick.
//! Space freed by replaced and removed files counts only after the new files are in
//! place, except in case 2, where old files are deleted one at a time before their new
//! copies are written. See "Space" in `docs/plans/2026-11-15-stick-updater.md`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use prepstick_common::release::Component;
use serde::Serialize;

use crate::backup;
use crate::journal::STAGING_DIR;
use crate::prepare::{Mode, Prepared};
use crate::volume::{Volume, VolumeInfo};
use crate::{UPDATE_DIR_BYTES, margin};

/// Where the `data/` backup goes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "to", content = "path")]
pub enum BackupChoice {
    /// `backups/pre-update-<from>-<to>/` on the stick.
    #[default]
    Stick,
    /// A folder on this computer the user picked.
    Folder(PathBuf),
    /// No backup, after the user read the warning.
    Skip,
}

/// What the user chose on the Update screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    /// Optional components to leave out (deleted from the stick).
    pub leave_out: BTreeSet<String>,
    pub backup: BackupChoice,
    /// Case 2: the user ticked "Prep Stick won't start until this finishes."
    pub agree_in_place: bool,
    /// TEST ONLY: use this margin instead of 512 MiB or 1% (small disk images).
    pub margin_override: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceCase {
    /// 1. Enough space: the stick works at every moment until the commit.
    Enough,
    /// 2. Enough only after old files are deleted, one at a time.
    AfterDeleting,
    /// 3. Not enough even after deleting old files: the user makes room.
    NotEnough,
    /// 4. The release needs a bigger stick.
    TooSmall,
}

impl SpaceCase {
    pub fn number(self) -> u8 {
        match self {
            Self::Enough => 1,
            Self::AfterDeleting => 2,
            Self::NotEnough => 3,
            Self::TooSmall => 4,
        }
    }
}

/// One file to write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Write {
    pub path: String,
    pub component: String,
    pub sha256: String,
    pub bytes: u64,
    /// Size of the copy on the stick now, if any.
    pub old_bytes: Option<u64>,
    /// Already in `.update/staging/` with the right size (from a stopped run); checked
    /// again before it is used.
    pub staged: bool,
    /// Case 2: the old copy is deleted before the new one is written.
    pub in_place: bool,
}

/// An optional component the user may leave out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Optional {
    pub id: String,
    pub title: String,
    /// Bytes it takes on the stick now.
    pub on_stick_bytes: u64,
    /// Bytes this update writes for it.
    pub write_bytes: u64,
    pub left_out: bool,
    /// This filesystem can't hold one of its files.
    pub fs_blocked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub case: SpaceCase,
    pub mode: Mode,
    pub writes: Vec<Write>,
    /// Files of left-out components: deleted before anything is written.
    pub deletes_now: Vec<String>,
    /// `remove` files present on the stick: deleted at cleanup (case 2: at the start).
    pub deletes_after: Vec<String>,
    /// Components already on the stick that stay (add-ons a full update does not carry).
    #[serde(skip)]
    pub keep_components: Vec<Component>,
    pub total: u64,
    pub free: u64,
    /// Bytes needed, as computed for the case.
    pub need: u64,
    /// Free bytes plus what is deleted first.
    pub available: u64,
    /// Case 3: what is still missing.
    pub missing: u64,
    /// Case 3 with the backup on the stick, when skipping it or moving it would fit.
    pub backup_is_the_problem: bool,
    pub write_bytes: u64,
    pub write_files: usize,
    pub backup: BackupChoice,
    pub backup_bytes: u64,
    pub cluster: u64,
    pub fs: String,
    pub fs_note: Option<String>,
    /// Required components this filesystem can't hold (FAT32, files over 4 GiB).
    pub fs_blocked_required: Vec<String>,
    pub optional: Vec<Optional>,
    pub min_stick_bytes: u64,
}

fn file_bytes(root: &Path, rel: &str) -> Option<u64> {
    std::fs::metadata(root.join(rel))
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

impl Prepared {
    /// Work out the plan for `choices` with the volume's numbers now.
    pub fn plan(&self, choices: &Choices, volume: &dyn Volume) -> std::io::Result<Plan> {
        let info = volume.info(&self.root)?;
        Ok(self.plan_with(choices, &info))
    }

    pub fn plan_with(&self, choices: &Choices, info: &VolumeInfo) -> Plan {
        let root = &self.root;
        let full = self.mode != Mode::Addon;
        let stick_comps: &[Component] = self
            .stick
            .release
            .as_ref()
            .map_or(&[], |r| r.components.as_slice());

        // Optional components: in this release, or on the stick from an add-on.
        let mut optional: Vec<Optional> = Vec::new();
        let release_ids: BTreeSet<&str> = self
            .release
            .components
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        let on_stick = |c: &Component| -> u64 {
            c.files
                .iter()
                .filter_map(|f| file_bytes(root, &f.path))
                .map(|n| info.on_disk(n))
                .sum()
        };
        for c in self.release.components.iter().filter(|c| !c.required) {
            let stick_c = stick_comps.iter().find(|s| s.id == c.id).unwrap_or(c);
            optional.push(Optional {
                id: c.id.clone(),
                title: c.title().to_string(),
                on_stick_bytes: on_stick(stick_c),
                write_bytes: self
                    .files
                    .iter()
                    .filter(|f| f.component == c.id && !f.same)
                    .map(|f| f.bytes)
                    .sum(),
                left_out: choices.leave_out.contains(&c.id),
                fs_blocked: info
                    .max_file
                    .is_some_and(|max| c.files.iter().any(|f| f.bytes > max)),
            });
        }
        if full {
            for c in stick_comps
                .iter()
                .filter(|c| !c.required && !release_ids.contains(c.id.as_str()))
            {
                optional.push(Optional {
                    id: c.id.clone(),
                    title: c.title().to_string(),
                    on_stick_bytes: on_stick(c),
                    write_bytes: 0,
                    left_out: choices.leave_out.contains(&c.id),
                    fs_blocked: false,
                });
            }
        }
        let left_out =
            |id: &str| choices.leave_out.contains(id) && optional.iter().any(|o| o.id == id);

        // Writes.
        let staging = root.join(STAGING_DIR);
        let mut writes: Vec<Write> = self
            .files
            .iter()
            .filter(|f| !f.same && !left_out(&f.component))
            .map(|f| Write {
                path: f.path.clone(),
                component: f.component.clone(),
                sha256: f.sha256.clone(),
                bytes: f.bytes,
                old_bytes: f.old_bytes,
                staged: file_bytes(&staging, &f.path) == Some(f.bytes),
                in_place: false,
            })
            .collect();

        // Deletes: left-out components now; `remove` at cleanup.
        let release_paths: BTreeSet<String> = self
            .release
            .files()
            .map(|(_, f)| f.path.to_lowercase())
            .collect();
        // Paths a component of this release keeps on the stick: a left-out component that
        // shares one (an add-on folded into a required component) must not delete it, as
        // the release's copy may be `same` and never written.
        let kept_release_paths: BTreeSet<String> = self
            .release
            .files()
            .filter(|(c, _)| !left_out(&c.id))
            .map(|(_, f)| f.path.to_lowercase())
            .collect();
        let mut deletes_now = BTreeSet::new();
        for id in &choices.leave_out {
            let comps = self
                .release
                .components
                .iter()
                .chain(stick_comps.iter())
                .filter(|c| &c.id == id && !c.required);
            for c in comps {
                for f in &c.files {
                    if file_bytes(root, &f.path).is_some()
                        && !kept_release_paths.contains(&f.path.to_lowercase())
                    {
                        deletes_now.insert(f.path.clone());
                    }
                }
            }
        }
        let deletes_after: Vec<String> = if full {
            self.release
                .remove
                .iter()
                .filter(|p| !release_paths.contains(&p.to_lowercase()))
                .filter(|p| !deletes_now.contains(*p) && file_bytes(root, p).is_some())
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        // A kept component loses the files `remove` deletes and the files a component of
        // this release now lists (an add-on renamed or folded into another component), and
        // goes when it has none left, so the new release.json lists each path once and
        // SHA256SUMS names only files that stay.
        let removed: BTreeSet<String> = deletes_after.iter().map(|p| p.to_lowercase()).collect();
        let keep_components: Vec<Component> = stick_comps
            .iter()
            .filter(|c| !release_ids.contains(c.id.as_str()) && !left_out(&c.id))
            .filter(|c| !full || !c.required)
            .filter_map(|c| {
                let mut c = c.clone();
                let had = c.files.len();
                c.files.retain(|f| {
                    let p = f.path.to_lowercase();
                    !removed.contains(&p) && !release_paths.contains(&p)
                });
                (had == 0 || !c.files.is_empty()).then_some(c)
            })
            .collect();

        // Filesystem.
        let mut fs_blocked_required = Vec::new();
        if let Some(max) = info.max_file {
            for c in self.release.components.iter().filter(|c| c.required) {
                if c.files.iter().any(|f| f.bytes > max) {
                    fs_blocked_required.push(c.title().to_string());
                }
            }
        }

        // Space.
        // A backup a stopped run made for this file is reused, so it needs no new room.
        let backup_bytes = match &choices.backup {
            BackupChoice::Stick if self.backup_made().is_none() => {
                backup::dir_size(&root.join("data"), info.cluster).0
            }
            _ => 0,
        };
        let sum_bytes = |paths: &mut dyn Iterator<Item = &String>| -> u64 {
            paths
                .filter_map(|p| file_bytes(root, p))
                .map(|n| info.on_disk(n))
                .sum()
        };
        let freed_now = sum_bytes(&mut deletes_now.iter());
        let freed_after = sum_bytes(&mut deletes_after.iter());
        let fixed = UPDATE_DIR_BYTES
            + choices
                .margin_override
                .unwrap_or_else(|| margin(info.total));
        let n = |w: &Write| if w.staged { 0 } else { info.on_disk(w.bytes) };
        let o = |w: &Write| w.old_bytes.map_or(0, |b| info.on_disk(b));
        // Staged files from an older attempt that this plan does not use: `run` deletes
        // them before it writes anything.
        let freed_staging: u64 = crate::run::unused_staged(&staging, &writes)
            .iter()
            .map(|(_, n)| info.on_disk(*n))
            .sum();
        let available = info.free + freed_now + freed_staging;
        let need_enough = |backup: u64| fixed + backup + writes.iter().map(n).sum::<u64>();
        let min = self
            .header
            .min_stick_bytes
            .max(self.release.min_stick_bytes);

        let mut need = need_enough(backup_bytes);
        let mut missing = 0;
        let case = if min > info.total {
            SpaceCase::TooSmall
        } else if available >= need {
            SpaceCase::Enough
        } else {
            // Case 2: replace the largest old files in place until it fits.
            let available2 = available + freed_after;
            let mut order: Vec<usize> = (0..writes.len())
                .filter(|&i| o(&writes[i]) > 0 && !writes[i].staged)
                .collect();
            order.sort_by_key(|&i| std::cmp::Reverse(o(&writes[i])));
            let need2 = |ws: &[Write], backup: u64| -> u64 {
                fixed
                    + backup
                    + ws.iter()
                        .map(|w| {
                            if w.in_place {
                                n(w).saturating_sub(o(w))
                            } else {
                                n(w)
                            }
                        })
                        .sum::<u64>()
            };
            let mut fits = false;
            for &i in &order {
                writes[i].in_place = true;
                if need2(&writes, backup_bytes) <= available2 {
                    fits = true;
                    break;
                }
            }
            need = need2(&writes, backup_bytes);
            if fits {
                SpaceCase::AfterDeleting
            } else {
                for w in &mut writes {
                    w.in_place = false;
                }
                missing = need.saturating_sub(available2);
                SpaceCase::NotEnough
            }
        };
        let backup_is_the_problem =
            case == SpaceCase::NotEnough && backup_bytes > 0 && missing <= backup_bytes;

        Plan {
            case,
            mode: self.mode,
            write_bytes: writes.iter().map(|w| w.bytes).sum(),
            write_files: writes.len(),
            writes,
            deletes_now: deletes_now.into_iter().collect(),
            deletes_after,
            keep_components,
            total: info.total,
            free: info.free,
            need,
            available,
            missing,
            backup_is_the_problem,
            backup: choices.backup.clone(),
            backup_bytes,
            cluster: info.cluster,
            fs: info.fs.label(),
            fs_note: info.fs.note(),
            fs_blocked_required,
            optional,
            min_stick_bytes: min,
        }
    }
}
