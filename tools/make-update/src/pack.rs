//! Packing update files with `prepstick-update`'s builder, then reading each one back as
//! a launcher would before it is published.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use prepstick_common::release::{RELEASE_FILE, Release};
use prepstick_update::builder::{BuildOptions, Entry, LauncherSource, build_update_entries};
use prepstick_update::format::{DEFAULT_CHUNK_SIZE, EXTENSION, Header};
use prepstick_update::{Kind, UpdateFile};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::keys::BuildKeys;

/// One built file, as the download page lists it (`downloads.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Built {
    /// File name, `PrepStick-1.7.0.prepstick-update`.
    pub file: String,
    /// `full` or `addon`.
    pub kind: String,
    /// Release version.
    pub version: String,
    /// Add-on component id and its own version (add-ons only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub released: String,
    /// Size of the update file.
    pub bytes: u64,
    /// SHA-256 of the update file, for the download page and `SHA256SUMS`.
    pub sha256: String,
    /// Bytes the release's files take (before skipping files that already match).
    pub content_bytes: u64,
    pub min_stick_bytes: u64,
}

/// What one file is built from.
pub struct Job<'a> {
    pub release: &'a Release,
    /// Source on disk of each release file, by stick path.
    pub sources: &'a BTreeMap<String, PathBuf>,
    pub launchers: &'a [LauncherSource],
    pub released: &'a str,
    pub chunk_size: u32,
    pub keys: &'a BuildKeys,
    pub out: &'a Path,
}

/// Build one update file at `job.out` and check it. Writes `release.json` to a temp file
/// beside `out` while building.
pub fn build_one(job: &Job) -> Result<Header> {
    let r = job.release;
    r.check()?;
    let kind = match r.kind.as_str() {
        "full" => Kind::Full,
        "addon" => Kind::Addon,
        k => bail!("kind {k}"),
    };
    if kind == Kind::Full && job.launchers.is_empty() {
        bail!("a full update file needs at least one launcher");
    }
    if job.out.exists() {
        bail!("{} exists; give a new --out folder", job.out.display());
    }
    let release_tmp = job.out.with_extension("release.json.tmp");
    fs::write(&release_tmp, r.to_json())?;
    let mut entries = vec![Entry {
        path: RELEASE_FILE.into(),
        source: release_tmp.clone(),
    }];
    for (_, f) in r.files() {
        let src = job
            .sources
            .get(&f.path)
            .with_context(|| format!("no source for {}", f.path))?;
        entries.push(Entry {
            path: f.path.clone(),
            source: src.clone(),
        });
    }
    let mut o = BuildOptions::new(&r.version);
    o.released = job.released.into();
    o.kind = kind;
    o.components = r.components.iter().map(|c| c.id.clone()).collect();
    o.chunk_size = job.chunk_size;
    o.min_stick_bytes = r.min_stick_bytes;
    o.launchers = if kind == Kind::Full {
        job.launchers.to_vec()
    } else {
        Vec::new()
    };
    o.signing = job.keys.signing.clone();
    o.recipients = job.keys.launcher.clone();
    let built = build_update_entries(&entries, &o, job.out);
    let _ = fs::remove_file(&release_tmp);
    let header = match built {
        Ok(h) => h,
        Err(e) => {
            // A part-written file (disk full, a read error) must not stay under its
            // publish name.
            let _ = fs::remove_file(job.out);
            return Err(anyhow::Error::new(e).context(format!("building {}", job.out.display())));
        }
    };
    if let Err(e) = check_built(job.out, r, job.keys) {
        // Never leave a file that failed its check where it could be published.
        let bad = job.out.with_extension(format!("{EXTENSION}.failed"));
        let _ = fs::rename(job.out, &bad);
        return Err(e.context(format!(
            "{} failed its check (kept as {})",
            job.out.display(),
            bad.display()
        )));
    }
    Ok(header)
}

/// Read `file` back as a launcher would: every signing key verifies, every launcher key
/// unwraps the content key, the whole body decrypts with its signed hash, the launchers
/// match the header, `release.json` is the one built, and every release file in the body
/// has its listed size and SHA-256 (the image did not change while it was packed).
pub fn check_built(file: &Path, release: &Release, keys: &BuildKeys) -> Result<()> {
    check_keys(file, keys)?;
    check_body(file, release, keys)
}

/// Every signing key verifies `file` and every launcher key opens it.
pub fn check_keys(file: &Path, keys: &BuildKeys) -> Result<()> {
    for s in 0..keys.signing.len() {
        let k = keys.reader(s, 0);
        UpdateFile::open(file)?
            .verify(&k)
            .with_context(|| format!("signature by {} does not verify", keys.signing[s].0))?;
    }
    for l in 0..keys.launcher.len() {
        let k = keys.reader(0, l);
        UpdateFile::open(file)?
            .verify(&k)?
            .unwrap_key(&k)
            .with_context(|| format!("launcher key {} can't open it", keys.launcher[l].0))?;
    }
    Ok(())
}

fn check_body(file: &Path, release: &Release, keys: &BuildKeys) -> Result<()> {
    let k = keys.reader(0, 0);
    let v = UpdateFile::open(file)?.verify(&k)?;
    let key = v.unwrap_key(&k)?;
    let header = v.header().clone();
    let launchers: BTreeMap<&str, (&str, u64)> = header
        .launchers
        .iter()
        .map(|l| (l.path.as_str(), (l.sha256.as_str(), l.bytes)))
        .collect();
    let want: BTreeMap<&str, (&str, u64)> = release
        .files()
        .map(|(_, f)| (f.path.as_str(), (f.sha256.as_str(), f.bytes)))
        .collect();
    let mut seen = 0usize;
    let mut body = v.body(&key)?;
    {
        let mut ar = tar::Archive::new(&mut body);
        for e in ar.entries()? {
            let mut e = e?;
            let path = e.path()?.to_string_lossy().replace('\\', "/");
            let mut h = Sha256::new();
            let mut buf = vec![0u8; 1 << 20];
            let mut n = 0u64;
            let mut json = Vec::new();
            loop {
                let k = e.read(&mut buf)?;
                if k == 0 {
                    break;
                }
                h.update(&buf[..k]);
                n += k as u64;
                if path == RELEASE_FILE {
                    json.extend_from_slice(&buf[..k]);
                }
            }
            let sha = hex::encode(h.finalize());
            if path == RELEASE_FILE {
                let got = Release::parse(&json)?;
                if &got != release {
                    bail!("release.json in the body is not the one built");
                }
            } else if let Some((s, b)) = launchers.get(path.as_str()) {
                if *s != sha || *b != n {
                    bail!("{path} does not match the header");
                }
            } else if let Some((s, b)) = want.get(path.as_str()) {
                if *s != sha || *b != n {
                    bail!(
                        "{path} changed while it was packed (its SHA-256 or size is not the \
                         one in release.json)"
                    );
                }
                seen += 1;
            } else {
                bail!("{path} is in the body but not in release.json");
            }
        }
    }
    body.finish()?;
    if seen != want.len() {
        bail!("the body holds {seen} of the {} release files", want.len());
    }
    Ok(())
}

/// Hex SHA-256 of a file.
pub fn file_sha256(p: &Path) -> Result<String> {
    crate::image::sha256_file(p)
}

/// Record a built file for `downloads.json`.
pub fn describe(file: &Path, release: &Release, released: &str) -> Result<Built> {
    let name = file
        .file_name()
        .context("file name")?
        .to_string_lossy()
        .into_owned();
    let addon = (release.kind == "addon").then(|| &release.components[0]);
    Ok(Built {
        file: name,
        kind: release.kind.clone(),
        version: release.version.clone(),
        component: addon.map(|c| c.id.clone()),
        component_version: addon.and_then(|c| c.version.clone()),
        title: addon.map(|c| c.title().to_string()),
        released: released.into(),
        bytes: fs::metadata(file)?.len(),
        sha256: file_sha256(file)?,
        content_bytes: release.total_bytes(),
        min_stick_bytes: release.min_stick_bytes,
    })
}

/// The files an earlier release published: `dir/downloads.json`, by file name.
pub fn read_listing(dir: &Path) -> Result<BTreeMap<String, Built>> {
    #[derive(Deserialize)]
    struct Listing {
        files: Vec<Built>,
    }
    let p = dir.join("downloads.json");
    let l: Listing = serde_json::from_slice(
        &fs::read(&p).with_context(|| format!("cannot read {}", p.display()))?,
    )
    .with_context(|| format!("{} is not a downloads.json", p.display()))?;
    Ok(l.files.into_iter().map(|b| (b.file.clone(), b)).collect())
}

/// Write `downloads.json` and `SHA256SUMS` for the built files into `dir`.
pub fn write_listing(dir: &Path, built: &[Built]) -> Result<()> {
    let mut json = serde_json::to_string_pretty(&serde_json::json!({
        "schema": 1,
        "files": built,
    }))?;
    json.push('\n');
    fs::write(dir.join("downloads.json"), json)?;
    let mut sums = String::new();
    for b in built {
        sums.push_str(&format!("{}  {}\n", b.sha256, b.file));
    }
    fs::write(dir.join("SHA256SUMS"), sums)?;
    Ok(())
}

pub const DEFAULT_CHUNK: u32 = DEFAULT_CHUNK_SIZE;
