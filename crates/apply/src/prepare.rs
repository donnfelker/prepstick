//! Prepare: verify the update file, read `release.json`, apply the version rules, and
//! check the stick. Nothing on the stick is changed here.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use prepstick_common::StickInfo;
use prepstick_common::release::{RELEASE_FILE, Release, parse_sums};
use prepstick_update::format::Header;
use prepstick_update::version::{Relation, relation};
use prepstick_update::{ContentKey, Keys, Kind, UpdateError, UpdateFile, VerifiedUpdate, Version};
use sha2::{Digest, Sha256};

use crate::error::ApplyError;
use crate::journal::{self, Journal};
use crate::{Phase, Progress, ProgressFn};

/// `release.json` is small; refuse anything absurd before reading it into memory.
const MAX_RELEASE_JSON: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// A full file newer than the stick.
    Update,
    /// A full file with the stick's own version: rewrites every file whose hash differs.
    Repair,
    /// A full file onto a stick with no `VERSION` (an empty drive, the digital edition).
    Install,
    /// An add-on file: only its components are written.
    Addon,
}

/// What is on the stick now.
#[derive(Debug, Clone, Default)]
pub struct StickState {
    /// From `VERSION`; `None` when there is none.
    pub version: Option<String>,
    pub built: Option<String>,
    /// The stick's `release.json` (written by earlier updates), if any.
    pub release: Option<Release>,
    /// `SHA256SUMS`, path to hex hash.
    pub sums: BTreeMap<String, String>,
}

impl StickState {
    pub fn read(root: &Path) -> Self {
        let info = fs::read_to_string(root.join("VERSION"))
            .ok()
            .and_then(|t| StickInfo::parse(&t));
        Self {
            version: info.as_ref().map(|i| i.version.clone()),
            built: info.and_then(|i| i.built),
            release: fs::read(root.join(RELEASE_FILE))
                .ok()
                .and_then(|b| Release::parse(&b).ok()),
            sums: fs::read_to_string(root.join("SHA256SUMS"))
                .map(|t| parse_sums(&t))
                .unwrap_or_default(),
        }
    }
}

/// One release file against the stick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileState {
    pub component: String,
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    /// Size of the file on the stick now; `None` when it is missing.
    pub old_bytes: Option<u64>,
    /// The file on the stick already matches.
    pub same: bool,
}

/// A checked update file and the stick it applies to.
pub struct Prepared {
    pub file: PathBuf,
    pub root: PathBuf,
    pub header: Header,
    pub release: Release,
    pub mode: Mode,
    pub stick: StickState,
    pub files: Vec<FileState>,
    /// The update file is on the stick (deleted after a successful update).
    pub file_on_stick: bool,
    pub file_bytes: u64,
    /// An unfinished case 2 journal for this same file, picked up by `run`.
    pub journal: Option<Journal>,
    pub(crate) verified: VerifiedUpdate,
    pub(crate) key: ContentKey,
}

impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prepared")
            .field("file", &self.file)
            .field("mode", &self.mode)
            .field("version", &self.release.version)
            .finish_non_exhaustive()
    }
}

/// A reader that reports progress as plain bytes go by.
pub(crate) struct Counting<'a, R> {
    pub inner: R,
    pub done: u64,
    pub total: u64,
    pub phase: Phase,
    pub progress: &'a ProgressFn,
    last: u64,
}

impl<'a, R> Counting<'a, R> {
    pub fn new(inner: R, total: u64, phase: Phase, progress: &'a ProgressFn) -> Self {
        Self {
            inner,
            done: 0,
            total,
            phase,
            progress,
            last: 0,
        }
    }
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.done += n as u64;
        if self.done - self.last >= 4 * 1024 * 1024 || n == 0 {
            self.last = self.done;
            (self.progress)(Progress::new(self.phase, self.done, self.total));
        }
        Ok(n)
    }
}

/// An I/O error from the body tar: the body's own error, or "damaged".
pub(crate) fn tar_err(e: io::Error) -> ApplyError {
    match UpdateError::from_io(e) {
        UpdateError::Io(e) if crate::volume::is_disk_full(&e) => ApplyError::Io(e),
        UpdateError::Io(e) => ApplyError::Damaged(format!("body tar: {e}")),
        other => ApplyError::Update(other),
    }
}

/// The path of a tar entry, `/` separated. `None` for anything unsafe.
pub(crate) fn entry_path<R: Read>(e: &tar::Entry<'_, R>) -> Result<String, ApplyError> {
    let p = e
        .path()
        .map_err(tar_err)?
        .to_string_lossy()
        .replace('\\', "/");
    Ok(p)
}

/// SHA-256 (hex) of a file, reporting progress through `tick` (bytes read).
pub fn sha256_file(path: &Path, tick: &mut dyn FnMut(u64)) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        tick(n as u64);
    }
    Ok(hex::encode(h.finalize()))
}

fn is_under(file: &Path, root: &Path) -> bool {
    match (fs::canonicalize(file), fs::canonicalize(root)) {
        (Ok(f), Ok(r)) => f.starts_with(r),
        _ => false,
    }
}

/// Open and check `file` for the stick at `root`.
pub fn prepare(
    file: &Path,
    root: &Path,
    keys: &Keys,
    progress: &ProgressFn,
) -> Result<Prepared, ApplyError> {
    let opened = UpdateFile::open(file)?;
    let file_bytes = fs::metadata(file)?.len();
    let verified = opened.verify(keys)?;
    let key = verified.unwrap_key(keys)?;
    let header = verified.header().clone();
    if header.kind == Kind::Unknown {
        return Err(ApplyError::NewerKind("unknown".into()));
    }

    // Pass 1: the whole body, so its signed hash is checked before the stick is touched,
    // and the entries are known.
    let (release, entries) = read_body(&verified, &key, &header, progress)?;
    if release.version != header.version || release.kind != header.kind.as_str() {
        return Err(ApplyError::Damaged(
            "release.json does not match the header".into(),
        ));
    }
    for (_, f) in release.files() {
        match entries.get(&f.path) {
            Some(&n) if n == f.bytes => {}
            Some(_) => {
                return Err(ApplyError::Damaged(format!(
                    "{} has the wrong size",
                    f.path
                )));
            }
            None => return Err(ApplyError::Damaged(format!("{} is missing", f.path))),
        }
    }

    let stick = StickState::read(root);
    let update: Version = header
        .version
        .parse()
        .map_err(|e: String| ApplyError::Damaged(e))?;
    let mode = match (header.kind, &stick.version) {
        (Kind::Addon, _) => Mode::Addon,
        (_, None) => Mode::Install,
        (_, Some(v)) => {
            let have: Version = v.parse().map_err(|_| {
                ApplyError::Damaged(format!("the stick's VERSION ({v}) is not a version"))
            })?;
            match relation(&have, &update) {
                Relation::Newer => Mode::Update,
                Relation::Same => Mode::Repair,
                Relation::Older => {
                    return Err(ApplyError::Older {
                        stick: have.to_string(),
                        update: update.to_string(),
                    });
                }
            }
        }
    };
    let files = check_stick(root, &release, &stick, mode, progress)?;
    let journal = match journal::read(root) {
        Ok(Some(j)) if !j.staging_complete && j.body_sha256 == header.body_sha256 => Some(j),
        _ => None,
    };
    Ok(Prepared {
        file: file.to_path_buf(),
        root: root.to_path_buf(),
        file_on_stick: is_under(file, root),
        file_bytes,
        header,
        release,
        mode,
        stick,
        files,
        journal,
        verified,
        key,
    })
}

fn read_body(
    verified: &VerifiedUpdate,
    key: &ContentKey,
    header: &Header,
    progress: &ProgressFn,
) -> Result<(Release, HashMap<String, u64>), ApplyError> {
    let body = verified.body(key)?;
    let counting = Counting::new(body, header.plain_bytes, Phase::Verifying, progress);
    let mut ar = tar::Archive::new(counting);
    let mut release = None;
    let mut entries = HashMap::new();
    for e in ar.entries().map_err(tar_err)? {
        let mut e = e.map_err(tar_err)?;
        let path = entry_path(&e)?;
        if !e.header().entry_type().is_file() {
            return Err(ApplyError::Damaged(format!("{path} is not a file")));
        }
        if path.starts_with("launcher/") {
            continue;
        }
        if !prepstick_common::release::is_safe_path(&path) {
            return Err(ApplyError::Damaged(format!("unsafe path {path:?}")));
        }
        let size = e.size();
        if path == RELEASE_FILE {
            if size > MAX_RELEASE_JSON {
                return Err(ApplyError::Damaged("release.json is too large".into()));
            }
            let mut b = Vec::with_capacity(size as usize);
            e.read_to_end(&mut b).map_err(tar_err)?;
            release = Some(Release::parse(&b)?);
            continue;
        }
        if entries.insert(path.clone(), size).is_some() {
            return Err(ApplyError::Damaged(format!("{path} is in the body twice")));
        }
    }
    ar.into_inner().inner.finish()?;
    let release = release.ok_or_else(|| ApplyError::Damaged("no release.json".into()))?;
    Ok((release, entries))
}

fn check_stick(
    root: &Path,
    release: &Release,
    stick: &StickState,
    mode: Mode,
    progress: &ProgressFn,
) -> Result<Vec<FileState>, ApplyError> {
    let mut out = Vec::new();
    let mut to_hash = Vec::new();
    for (c, f) in release.files() {
        let dest = root.join(&f.path);
        let mut s = FileState {
            component: c.id.clone(),
            path: f.path.clone(),
            sha256: f.sha256.clone(),
            bytes: f.bytes,
            old_bytes: None,
            same: false,
        };
        match fs::metadata(&dest) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
            Ok(m) if m.is_dir() => return Err(ApplyError::InTheWay(f.path.clone())),
            Ok(m) => {
                s.old_bytes = Some(m.len());
                if m.len() == f.bytes {
                    // SHA256SUMS vouches for it, unless this is a Repair.
                    if mode != Mode::Repair && stick.sums.get(&f.path) == Some(&f.sha256) {
                        s.same = true;
                    } else {
                        to_hash.push(out.len());
                    }
                }
            }
        }
        out.push(s);
    }
    let total: u64 = to_hash.iter().map(|&i| out[i].bytes).sum();
    let mut done = 0u64;
    progress(Progress::new(Phase::Checking, 0, total));
    for i in to_hash {
        let path = out[i].path.clone();
        let mut last = done;
        let got = sha256_file(&root.join(&path), &mut |n| {
            done += n;
            if done - last >= 16 * 1024 * 1024 {
                last = done;
                progress(Progress::new(Phase::Checking, done, total).file(&path));
            }
        })?;
        out[i].same = got == out[i].sha256;
    }
    progress(Progress::new(Phase::Checking, total, total));
    Ok(out)
}
