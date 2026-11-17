//! Case 3: what takes room on the stick, so the user can choose what to remove.
//! Prep Stick never deletes files it did not put there, nor photos or documents.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;

use crate::backup::{self, BackupDir};
use crate::prepare::Prepared;

/// Folders that belong to the OS, not to anyone's files.
const SYSTEM: [&str; 7] = [
    ".fseventsd",
    ".Spotlight-V100",
    ".Trashes",
    ".TemporaryItems",
    "System Volume Information",
    "$RECYCLE.BIN",
    ".DS_Store",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Folder {
    /// Top-level folder (or `(stick root)` for loose files).
    pub folder: String,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Room {
    /// Files Prep Stick did not put there, by folder, largest first.
    pub other: Vec<Folder>,
    /// `backups/pre-update-*`, newest first.
    pub backups: Vec<BackupDir>,
    /// Bytes of the update file when it is on the stick.
    pub update_file_on_stick: Option<u64>,
    /// `data/images` (chat photos).
    pub photos_bytes: u64,
    /// `data/documents` (added documents).
    pub documents_bytes: u64,
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<(String, u64)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("._") || name == ".DS_Store" {
            continue;
        }
        let p = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), &p, out),
            Ok(t) if t.is_file() => out.push((p, e.metadata().map_or(0, |m| m.len()))),
            _ => {}
        }
    }
}

impl Prepared {
    pub fn room(&self) -> Room {
        let root = &self.root;
        let mut known: BTreeSet<String> = self
            .release
            .files()
            .map(|(_, f)| f.path.to_lowercase())
            .collect();
        if let Some(r) = &self.stick.release {
            known.extend(r.files().map(|(_, f)| f.path.to_lowercase()));
        }
        known.extend(self.stick.sums.keys().map(|p| p.to_lowercase()));
        for p in prepstick_common::release::GENERATED_PATHS {
            known.insert(p.to_lowercase());
        }
        let mut files = Vec::new();
        walk(root, "", &mut files);
        let mut by_folder: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for (p, n) in files {
            let top = p.split('/').next().unwrap_or("");
            let skip = matches!(top, "data" | "backups" | ".update")
                || SYSTEM.contains(&top)
                || top.starts_with("._")
                || p.to_ascii_lowercase().ends_with(".prepstick-update")
                || known.contains(&p.to_lowercase());
            if skip {
                continue;
            }
            let folder = if p.contains('/') {
                top.to_string()
            } else {
                "(stick root)".to_string()
            };
            let e = by_folder.entry(folder).or_default();
            e.0 += n;
            e.1 += 1;
        }
        let mut other: Vec<Folder> = by_folder
            .into_iter()
            .map(|(folder, (bytes, files))| Folder {
                folder,
                bytes,
                files,
            })
            .collect();
        other.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.folder.cmp(&b.folder)));
        Room {
            other,
            backups: backup::list(&root.join("backups")),
            update_file_on_stick: self.file_on_stick.then_some(self.file_bytes),
            photos_bytes: backup::dir_size(&root.join("data/images"), 1).0,
            documents_bytes: backup::dir_size(&root.join("data/documents"), 1).0,
        }
    }
}
