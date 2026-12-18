//! Build the bundled library: parse source articles, refuse excluded sources, write
//! one FTS5 index file per pack, copy dated packs, and write `LICENSES.md`. `tools/library-build`
//! is a thin CLI over this module.
//!
//! # Input format
//!
//! One folder per pack, holding a `pack.toml` or `pack.json` and one markdown file per
//! article:
//!
//! ```text
//! seed/
//!   pack.toml            id = "seed"  name = "Seed"  date = "2026-11-05"
//!   ready-gov-water.md
//! ```
//!
//! Each article starts with a front matter block:
//!
//! ```text
//! ---
//! id: ready-gov-water
//! title: Water
//! source_url: https://www.ready.gov/water
//! license: public-domain
//! credit: (optional; required for MedlinePlus and CC BY content)
//! pack: seed            (optional; must match the folder's pack)
//! weight: 1.5           (optional; defaults to 1.5 for .gov/.mil, else 1.0)
//! category: Water       (optional; browse group, "Other" when missing)
//! original: originals/guide.pdf   (optional; the source file, kept in the pack)
//! ---
//! # Water
//! ...
//! ```
//!
//! The body may hold two kinds of marker blocks, each on its own between blank lines
//! (see [`crate::chunk::chunk_annotated`]): `<!-- page N -->` where PDF page N starts,
//! and `![alt](images/<file> "<source url>")` for a picture kept from the original
//! page. They are taken out of the passage text; the page and pictures are stored next
//! to it. Files named by `original:` and by picture markers must be in the pack's
//! `originals/` and `images/` folders.
//!
//! # Output
//!
//! ```text
//! <out>/index/<pack>.sqlite     one complete index per pack (see `crate::bundled`)
//! <out>/packs/<pack>-<date>/   copies of the pack's source files, plus the
//!                              originals/ and images/ files the articles use
//! <out>/LICENSES.md            notices and credits of the essentials pack
//! <out>/LICENSES-<pack>.md     credits of every other pack (an add-on of its own)
//! ```
//!
//! Index files of other packs already in `<out>/index/` are kept: the app searches
//! every `<pack>.sqlite` there, so a pack can be built on its own. Article ids must
//! be unique across all of them, and the build checks this. `library-build embed`
//! writes each pack's `<pack>.vectors.bin`; `library-build split` turns an older
//! single `library.sqlite` into per-pack files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use rusqlite::Connection;
use serde::Deserialize;

use crate::schema;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PackManifest {
    pub id: String,
    pub name: String,
    /// ISO date, `YYYY-MM-DD`.
    pub date: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SourceArticle {
    pub id: String,
    pub title: String,
    pub source_url: String,
    pub license: String,
    pub credit: Option<String>,
    pub pack: Option<String>,
    pub weight: Option<f64>,
    /// Browse category (front matter `category`); `None` is listed as "Other".
    pub category: Option<String>,
    /// Source file kept in the pack, relative to the pack folder
    /// (`originals/<file>.pdf`, front matter `original`).
    pub original: Option<String>,
    /// Markdown body after the front matter.
    pub body: String,
}

/// One pack folder, parsed and checked.
#[derive(Debug, Clone)]
pub struct PackSource {
    pub dir: PathBuf,
    pub manifest: PackManifest,
    pub manifest_file: PathBuf,
    /// (source file, article)
    pub articles: Vec<(PathBuf, SourceArticle)>,
    /// Whether `articles` hold their whole bodies. Without them (see
    /// [`load_pack_lean`]) each body keeps only its picture marker blocks, and the
    /// builder reads the text again from the source file while it indexes.
    pub bodies: bool,
}

/// Build settings beyond the pack folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildOptions {
    /// Copy each article's markdown file into `<out>/packs/<pack>-<date>/`. The app
    /// reads passages from the index only, so a stick does not need the copies; a
    /// library that later builds a stick's index (`make-stick.sh` rebuilds from the
    /// pack folders) does.
    pub copy_articles: bool,
    /// Packs with more articles than this get their own license list
    /// (default [`LICENSE_LIST_INLINE_MAX`]).
    pub license_list_inline_max: usize,
}

impl Default for BuildOptions {
    fn default() -> Self {
        Self {
            copy_articles: true,
            license_list_inline_max: LICENSE_LIST_INLINE_MAX,
        }
    }
}

/// Packs with more articles than this list them in their own
/// `LICENSES-<pack>.md` instead of `LICENSES.md`, which the app sends whole to the
/// About page. For a pack that already has its own file (every pack but
/// [`REQUIRED_PACK`]), the file says the list is too long for the About page, which
/// shows only the part above the list.
pub const LICENSE_LIST_INLINE_MAX: usize = 100_000;

/// The pack every stick has. Its credits are in `LICENSES.md`. Every other pack is an
/// add-on (`pack-<id>` or `wikipedia-full` in an update file) and keeps its credits in
/// its own `LICENSES-<pack>.md`, which travels with it, so a stick lists only the packs
/// it holds (docs/decisions/2026-11-16-addon-pack-credits-in-own-file.md).
pub const REQUIRED_PACK: &str = "essentials";

/// The table header line that starts a pack's article list.
pub const ARTICLE_TABLE_HEADER: &str = "| Article | License | Credit | Source |";

#[derive(Debug, Clone, PartialEq)]
pub struct BuildReport {
    /// The index folder (`<out>/index`), as `Library::open` takes it.
    pub index: PathBuf,
    /// The index files written, one per pack, in input order.
    pub index_files: Vec<PathBuf>,
    pub licenses: PathBuf,
    pub packs: Vec<(String, usize, usize)>,
}

impl BuildReport {
    /// (pack id, article count, passage count) per pack.
    pub fn summary(&self) -> String {
        self.packs
            .iter()
            .map(|(id, a, p)| format!("{id}: {a} articles, {p} passages"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Read a pack folder: its manifest and every `*.md` article in it (sorted by name).
pub fn load_pack(dir: &Path) -> Result<PackSource> {
    load_pack_with(dir, true)
}

/// [`load_pack`] that checks every article but keeps only its metadata and picture
/// markers in memory, so a pack of a million articles loads in a few hundred MB.
pub fn load_pack_lean(dir: &Path) -> Result<PackSource> {
    load_pack_with(dir, false)
}

/// The picture marker blocks of a body, which is all [`article_files`] and the
/// license list need from it.
fn marker_blocks(body: &str) -> String {
    body.split("\n\n")
        .filter(|b| crate::chunk::image_marker(b).is_some())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn load_pack_with(dir: &Path, bodies: bool) -> Result<PackSource> {
    let toml = dir.join("pack.toml");
    let json = dir.join("pack.json");
    let (manifest, manifest_file) = if toml.is_file() {
        (
            parse_pack_toml(&std::fs::read_to_string(&toml)?)
                .with_context(|| format!("in {}", toml.display()))?,
            toml,
        )
    } else if json.is_file() {
        (
            serde_json::from_str::<PackManifest>(&std::fs::read_to_string(&json)?)
                .with_context(|| format!("in {}", json.display()))?,
            json,
        )
    } else {
        bail!("{} has no pack.toml or pack.json", dir.display());
    };
    check_slug(&manifest.id, "pack id")?;
    check_date(&manifest.date)?;
    if manifest.name.trim().is_empty() {
        bail!("pack {} has an empty name", manifest.id);
    }

    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|e| e == "md")
                && !p
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with(['.', '_']))
        })
        .collect();
    files.sort();
    let mut articles = Vec::new();
    for f in files {
        let text =
            std::fs::read_to_string(&f).with_context(|| format!("reading {}", f.display()))?;
        let a = parse_article(&text).with_context(|| format!("in {}", f.display()))?;
        if let Some(p) = &a.pack
            && p != &manifest.id
        {
            bail!(
                "{}: pack is {p} but the folder is pack {}",
                f.display(),
                manifest.id
            );
        }
        validate_article(&a).with_context(|| format!("in {}", f.display()))?;
        check_article_files(dir, &a).with_context(|| format!("in {}", f.display()))?;
        let mut a = a;
        if !bodies {
            a.body = marker_blocks(&a.body);
        }
        articles.push((f, a));
    }
    if articles.is_empty() {
        bail!("{} has no articles (*.md)", dir.display());
    }
    Ok(PackSource {
        dir: dir.to_path_buf(),
        manifest,
        manifest_file,
        articles,
        bodies,
    })
}

/// Folder in a pack for original source files.
pub const ORIGINALS_DIR: &str = "originals";
/// Folder in a pack for pictures kept from original pages.
pub const IMAGES_DIR: &str = "images";
/// File types an original may have.
pub const ORIGINAL_EXTENSIONS: &[&str] = &["pdf"];
/// File types a picture may have (no SVG: opened on its own it can run script).
pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp"];

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// Is `path` a plain file in one of the pack's file folders, with an allowed type?
/// (`originals/<file>.pdf` or `images/<file>.<png|jpg|...>`)
pub fn pack_file_ok(path: &str) -> bool {
    let Some((dir, name)) = path.split_once('/') else {
        return false;
    };
    let ext = extension(name);
    crate::chunk::is_plain_file_name(name)
        && match dir {
            ORIGINALS_DIR => ORIGINAL_EXTENSIONS.contains(&ext.as_str()),
            IMAGES_DIR => IMAGE_EXTENSIONS.contains(&ext.as_str()),
            _ => false,
        }
}

/// Files in the pack folder an article uses: its original and its pictures.
pub fn article_files(a: &SourceArticle) -> Vec<String> {
    let mut out: Vec<String> = a.original.iter().cloned().collect();
    for block in a.body.split("\n\n") {
        if let Some((path, _)) = crate::chunk::image_marker(block) {
            out.push(path);
        }
    }
    out
}

/// The article's original and pictures must be allowed types and present in the pack.
fn check_article_files(dir: &Path, a: &SourceArticle) -> Result<()> {
    if let Some(o) = &a.original
        && !(o.starts_with(&format!("{ORIGINALS_DIR}/")) && pack_file_ok(o))
    {
        bail!("original must be {ORIGINALS_DIR}/<file>.pdf with a plain file name, got {o:?}");
    }
    for f in article_files(a) {
        if !pack_file_ok(&f) {
            bail!("{f:?} is not an allowed original or picture (types: pdf; png, jpg, gif, webp)");
        }
        let p = dir.join(&f);
        let meta =
            std::fs::symlink_metadata(&p).with_context(|| format!("{} is missing", p.display()))?;
        if !meta.is_file() {
            bail!("{} is not a regular file", p.display());
        }
    }
    Ok(())
}

/// Parse `key = "value"` lines (the subset of TOML a pack manifest needs).
pub fn parse_pack_toml(text: &str) -> Result<PackManifest> {
    let (mut id, mut name, mut date) = (None, None, None);
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line
            .split_once('=')
            .ok_or_else(|| anyhow!("line {}: expected key = \"value\"", n + 1))?;
        let v = v.trim();
        let v = v
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .ok_or_else(|| anyhow!("line {}: value must be a quoted string", n + 1))?
            .to_string();
        match k.trim() {
            "id" => id = Some(v),
            "name" => name = Some(v),
            "date" => date = Some(v),
            _ => {}
        }
    }
    Ok(PackManifest {
        id: id.context("missing id")?,
        name: name.context("missing name")?,
        date: date.context("missing date")?,
    })
}

/// Parse one article: front matter between `---` lines, then the markdown body.
pub fn parse_article(text: &str) -> Result<SourceArticle> {
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
    let rest = text
        .strip_prefix("---\n")
        .ok_or_else(|| anyhow!("article must start with a --- front matter block"))?;
    let end = rest
        .find("\n---\n")
        .or_else(|| rest.strip_suffix("\n---").map(|r| r.len()))
        .ok_or_else(|| anyhow!("front matter block is not closed with ---"))?;
    let (front, body) = rest.split_at(end);
    let body = body.trim_start_matches("\n---").trim_start_matches('\n');

    let mut get = std::collections::HashMap::new();
    for line in front.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line
            .split_once(':')
            .ok_or_else(|| anyhow!("front matter line has no colon: {line}"))?;
        let v = v.trim();
        let v = v
            .strip_prefix('"')
            .and_then(|x| x.strip_suffix('"'))
            .unwrap_or(v);
        get.insert(k.trim().to_string(), v.to_string());
    }
    let req = |k: &str| {
        get.get(k)
            .filter(|v| !v.trim().is_empty())
            .cloned()
            .ok_or_else(|| anyhow!("front matter is missing {k}"))
    };
    let opt = |k: &str| get.get(k).filter(|v| !v.trim().is_empty()).cloned();
    let weight = match opt("weight") {
        Some(w) => Some(
            w.parse::<f64>()
                .ok()
                .filter(|w| w.is_finite() && *w > 0.0 && *w <= 10.0)
                .ok_or_else(|| anyhow!("weight must be a number between 0 and 10"))?,
        ),
        None => None,
    };
    Ok(SourceArticle {
        id: req("id")?,
        title: clean_title(&req("title")?),
        source_url: req("source_url")?,
        license: req("license")?,
        credit: opt("credit"),
        pack: opt("pack"),
        weight,
        category: opt("category"),
        original: opt("original"),
        body: body.to_string(),
    })
}

/// A title with literal quote marks around the whole of it removed, so
/// `"Aquifex aeolicus"` sorts and browses under A, not "#". Quotes inside a title
/// (`'The All-Species Living Tree' Project`) are kept.
pub fn clean_title(title: &str) -> String {
    const PAIRS: &[(char, char)] = &[
        ('"', '"'),
        ('\'', '\''),
        ('\u{201C}', '\u{201D}'),
        ('\u{2018}', '\u{2019}'),
    ];
    let t = title.trim();
    for (open, close) in PAIRS {
        let core = t.trim_start_matches(*open).trim_end_matches(*close);
        let lead = t.chars().take_while(|c| c == open).count();
        let trail = t.chars().rev().take_while(|c| c == close).count();
        if lead > 0
            && lead == trail
            && !core.trim().is_empty()
            && !core.contains(*open)
            && !core.contains(*close)
        {
            return core.trim().to_string();
        }
    }
    t.to_string()
}

/// Hostname (lowercase, no `www.`, no port) and path of a URL.
fn host_and_path(url: &str) -> (String, String) {
    let lower = url.trim().to_ascii_lowercase();
    let no_scheme = lower.split_once("://").map(|(_, r)| r).unwrap_or(&lower);
    let (host, path) = match no_scheme.find('/') {
        Some(i) => (&no_scheme[..i], &no_scheme[i..]),
        None => (no_scheme, "/"),
    };
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = host.split(':').next().unwrap_or(host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    (host.to_string(), path.to_string())
}

fn host_is(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

/// Refuse sources the product must not ship (see the plan's exclusion checks).
pub fn check_exclusions(a: &SourceArticle) -> Result<()> {
    let (host, path) = host_and_path(&a.source_url);
    let reason = if host_is(&host, "medlineplus.gov") && path.starts_with("/ency/") {
        Some("the MedlinePlus A.D.A.M. medical encyclopedia is licensed content")
    } else if host_is(&host, "medlineplus.gov") && path.starts_with("/druginfo/meds/") {
        Some("MedlinePlus drug pages are ASHP monographs, which are licensed content")
    } else if host_is(&host, "ashp.org") {
        Some("ASHP monographs are licensed content")
    } else if host_is(&host, "wikihow.com") {
        Some("wikiHow is excluded (non-commercial license)")
    } else if host_is(&host, "ifixit.com") {
        Some("iFixit is excluded")
    } else if host_is(&host, "appropedia.org") {
        Some("Appropedia is excluded")
    } else if a.source_url.to_ascii_lowercase().contains("zimgit") || a.id.contains("zimgit") {
        Some("Kiwix zimgit collections are excluded")
    } else {
        None
    };
    if let Some(r) = reason {
        bail!("excluded source {}: {r}", a.source_url);
    }
    if is_non_commercial(&a.license) {
        bail!(
            "excluded license {} on {}: non-commercial (NC) licenses cannot ship",
            a.license,
            a.id
        );
    }
    Ok(())
}

/// Does a license name carry a non-commercial term?
pub fn is_non_commercial(license: &str) -> bool {
    let up = license.to_ascii_uppercase();
    up.contains("NONCOMMERCIAL")
        || up.contains("NON-COMMERCIAL")
        || up
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|t| t == "NC")
}

/// Normalized license id, or an error for licenses the library does not accept.
/// Accepted: `public-domain`, `CC0-1.0`, `CC-BY-<ver>`, `CC-BY-SA-<ver>`.
pub fn normalize_license(license: &str) -> Result<String> {
    if is_non_commercial(license) {
        bail!("non-commercial (NC) licenses cannot ship: {license}");
    }
    let l = license.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    if l == "public-domain" || l == "publicdomain" || l == "pd" {
        return Ok("public-domain".into());
    }
    if l == "cc0" || l == "cc0-1.0" {
        return Ok("CC0-1.0".into());
    }
    for (prefix, out) in [("cc-by-sa-", "CC-BY-SA-"), ("cc-by-", "CC-BY-")] {
        if let Some(ver) = l.strip_prefix(prefix)
            && !ver.is_empty()
            && ver.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            return Ok(format!("{out}{ver}"));
        }
    }
    bail!(
        "license {license} is not accepted. Use public-domain, CC0-1.0, CC-BY-<version>, or CC-BY-SA-<version>"
    )
}

pub fn is_share_alike(license: &str) -> bool {
    license.to_ascii_uppercase().starts_with("CC-BY-SA")
}

fn is_official(host: &str) -> bool {
    host.ends_with(".gov") || host.ends_with(".mil")
}

/// Relevance weight: the front matter value, else official (.gov/.mil) or default.
pub fn article_weight(a: &SourceArticle) -> f64 {
    a.weight.unwrap_or_else(|| {
        let (host, _) = host_and_path(&a.source_url);
        if is_official(&host) {
            schema::WEIGHT_OFFICIAL
        } else {
            schema::WEIGHT_DEFAULT
        }
    })
}

/// All checks one article must pass before it is indexed.
pub fn validate_article(a: &SourceArticle) -> Result<()> {
    check_slug(&a.id, "article id")?;
    if a.id.starts_with(crate::DOC_PREFIX) {
        bail!(
            "article id {} uses the doc- prefix, which is reserved for user documents",
            a.id
        );
    }
    if !(a.source_url.starts_with("https://") || a.source_url.starts_with("http://")) {
        bail!("source_url must be an http(s) URL: {}", a.source_url);
    }
    check_exclusions(a)?;
    let license = normalize_license(&a.license)?;
    let (host, _) = host_and_path(&a.source_url);
    if host_is(&host, "medlineplus.gov")
        && !a
            .credit
            .as_deref()
            .is_some_and(|c| c.contains("MedlinePlus"))
    {
        bail!(
            "MedlinePlus article {} needs its credit line (credit: Courtesy of MedlinePlus from the National Library of Medicine)",
            a.id
        );
    }
    if license.starts_with("CC-BY") && a.credit.is_none() {
        bail!(
            "{} is {license} and needs a credit line for attribution",
            a.id
        );
    }
    if a.body.trim().is_empty() {
        bail!("article {} has no text", a.id);
    }
    Ok(())
}

fn check_slug(s: &str, what: &str) -> Result<()> {
    if s.is_empty()
        || s.len() > 120
        || !s
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        || s.starts_with('-')
        || s.ends_with('-')
    {
        bail!("{what} {s:?} must use only a-z, 0-9, and - (and not start or end with -)");
    }
    Ok(())
}

fn check_date(d: &str) -> Result<()> {
    chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
        .map(|_| ())
        .map_err(|_| anyhow!("pack date {d:?} must be YYYY-MM-DD"))
}

/// Build everything under `out` from the given pack folders.
pub fn build_library(pack_dirs: &[PathBuf], out: &Path) -> Result<BuildReport> {
    build_library_with(pack_dirs, out, &BuildOptions::default())
}

/// [`build_library`] with options. Article bodies are read one at a time while
/// indexing ([`load_pack_lean`]), so memory stays small for very large packs.
pub fn build_library_with(
    pack_dirs: &[PathBuf],
    out: &Path,
    opts: &BuildOptions,
) -> Result<BuildReport> {
    if pack_dirs.is_empty() {
        bail!("no input pack folders given");
    }
    let packs = pack_dirs
        .iter()
        .map(|d| load_pack_lean(d))
        .collect::<Result<Vec<_>>>()?;
    let mut ids = HashSet::new();
    let mut pack_ids = HashSet::new();
    for p in &packs {
        if !pack_ids.insert(p.manifest.id.clone()) {
            bail!("pack id {} appears twice", p.manifest.id);
        }
        for (f, a) in &p.articles {
            if !ids.insert(a.id.clone()) {
                bail!(
                    "article id {} appears twice (again in {})",
                    a.id,
                    f.display()
                );
            }
        }
    }

    let index_dir = out.join("index");
    std::fs::create_dir_all(&index_dir)?;
    check_ids_against_other_packs(&index_dir, &packs, &ids)?;
    let mut counts = Vec::new();
    let mut index_files = Vec::new();
    for p in &packs {
        let index = crate::bundled::pack_index_file(&index_dir, &p.manifest.id);
        let tmp = index.with_extension("sqlite.tmp");
        let _ = std::fs::remove_file(&tmp);
        counts.extend(write_index(std::slice::from_ref(p), &tmp)?);
        if index.exists() {
            std::fs::remove_file(&index)?;
        }
        std::fs::rename(&tmp, &index)?;
        index_files.push(index);
    }

    let packs_dir = out.join("packs");
    for p in &packs {
        let dest = packs_dir.join(format!("{}-{}", p.manifest.id, p.manifest.date));
        if dest.exists() {
            std::fs::remove_dir_all(&dest)?;
        }
        std::fs::create_dir_all(&dest)?;
        let name = p.manifest_file.file_name().context("manifest name")?;
        std::fs::copy(&p.manifest_file, dest.join(name))?;
        let mut copied = HashSet::new();
        for (f, a) in &p.articles {
            if opts.copy_articles {
                std::fs::copy(f, dest.join(f.file_name().context("file name")?))?;
            }
            for rel in article_files(a) {
                if !copied.insert(rel.clone()) {
                    continue;
                }
                let to = dest.join(&rel);
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(p.dir.join(&rel), &to)
                    .with_context(|| format!("copying {}", p.dir.join(&rel).display()))?;
            }
        }
    }

    let licenses = write_licenses(&packs, out, opts.license_list_inline_max)?;

    Ok(BuildReport {
        index: index_dir,
        index_files,
        licenses,
        packs: packs
            .iter()
            .zip(counts)
            .map(|(p, n)| (p.manifest.id.clone(), p.articles.len(), n))
            .collect(),
    })
}

/// Write `<out>/LICENSES.md` for the [`REQUIRED_PACK`] (and `LICENSES-<pack>.md` when
/// it has more than `inline_max` articles) and `LICENSES-<pack>.md` for every other pack,
/// removing lists left by an earlier build. The lists cover exactly these packs, so a
/// stick that keeps only some packs writes them for those ([`write_licenses_for`],
/// `library-build licenses`).
pub fn write_licenses(packs: &[PackSource], out: &Path, inline_max: usize) -> Result<PathBuf> {
    std::fs::create_dir_all(out)?;
    let licenses = out.join("LICENSES.md");
    // A list left by an earlier build (of a pack now left out) must not stay behind.
    for e in std::fs::read_dir(out)? {
        let p = e?.path();
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.starts_with("LICENSES-") && name.ends_with(".md") {
            std::fs::remove_file(&p)?;
        }
    }
    std::fs::write(&licenses, licenses_md_with(packs, inline_max))?;
    use std::io::Write;
    for p in packs {
        let addon = is_addon_pack(&p.manifest);
        if !addon && p.articles.len() <= inline_max {
            continue;
        }
        let path = out.join(pack_license_file(&p.manifest));
        let mut w = std::io::BufWriter::new(std::fs::File::create(&path)?);
        if addon {
            w.write_all(addon_pack_head_md(p, inline_max).as_bytes())?;
        } else {
            writeln!(
                w,
                "# Library licenses: {} ({}, {})\n\nEvery article of this pack with its license, credit line, and source URL. The notices are in LICENSES.md.",
                p.manifest.name, p.manifest.id, p.manifest.date
            )?;
        }
        write_article_table(&mut w, p)?;
        w.flush()?;
    }
    Ok(licenses)
}

/// True for a pack that is not the [`REQUIRED_PACK`]: its credits go in its own file.
pub fn is_addon_pack(m: &PackManifest) -> bool {
    m.id != REQUIRED_PACK
}

/// The part of an add-on pack's `LICENSES-<pack>.md` above its article table: a
/// title, the notices its articles need, its original files and pictures, and the pack
/// heading.
fn addon_pack_head_md(p: &PackSource, inline_max: usize) -> String {
    let mut s = format!(
        "# Library licenses: {} ({}, {})\n\n\
         This pack is part of the Prep Stick library, a separate collection from the Prep Stick app. \
         Its articles keep the licenses listed here. \
         Each article below lists its license, its required credit line, and its original source URL.\n",
        p.manifest.name, p.manifest.id, p.manifest.date
    );
    s.push_str(&notices_md(&[p]));
    s.push_str(&files_md(&[p]));
    s.push_str(&format!(
        "\n## Pack: {} ({}, {})\n",
        p.manifest.name, p.manifest.id, p.manifest.date
    ));
    if p.articles.len() > inline_max {
        s.push_str(&format!(
            "\nThis pack has {} articles, too many to show in the app. The list of every article with its license, credit line, and source URL is below, in `{}` in the stick's `library` folder. Each article's credit line is also shown with it in the app.\n",
            p.articles.len(),
            pack_license_file(&p.manifest)
        ));
    }
    s
}

/// [`write_licenses`] for pack folders (each with its article markdown).
pub fn write_licenses_for(pack_dirs: &[PathBuf], out: &Path, inline_max: usize) -> Result<PathBuf> {
    if pack_dirs.is_empty() {
        bail!("no input pack folders given");
    }
    let packs = pack_dirs
        .iter()
        .map(|d| load_pack_lean(d))
        .collect::<Result<Vec<_>>>()?;
    if let Some(p) = packs.iter().find(|p| p.articles.is_empty()) {
        bail!(
            "{} has no article files (a library built with --no-article-copies cannot list its licenses again)",
            p.dir.display()
        );
    }
    write_licenses(&packs, out, inline_max)
}

/// Refuse a build whose article ids are also in another pack's index file in
/// `index_dir` (a file this build does not replace). The app opens them together and
/// finds an article by its id alone.
fn check_ids_against_other_packs(
    index_dir: &Path,
    packs: &[PackSource],
    ids: &HashSet<String>,
) -> Result<()> {
    let rebuilt: HashSet<&str> = packs.iter().map(|p| p.manifest.id.as_str()).collect();
    for f in crate::bundled::pack_index_files(index_dir)? {
        let stem = f
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if rebuilt.contains(stem.as_str()) {
            continue;
        }
        let conn = crate::open_read_only(&f)?;
        let mut stmt = conn
            .prepare("SELECT id, pack FROM articles")
            .with_context(|| format!("reading {}", f.display()))?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            if ids.contains(&id) {
                let pack: Option<String> = r.get(1)?;
                bail!(
                    "article id {id} is also in pack {} ({}); article ids must be unique across packs",
                    pack.unwrap_or_default(),
                    f.display()
                );
            }
        }
    }
    Ok(())
}

/// Write a fresh index at `path` holding `packs` (one pack for a stick's per-pack
/// file; several make an index of the older single-file layout). Returns the passage
/// count per pack.
pub fn write_index(packs: &[PackSource], path: &Path) -> Result<Vec<usize>> {
    let mut conn =
        Connection::open(path).with_context(|| format!("creating {}", path.display()))?;
    conn.pragma_update(None, "journal_mode", "OFF")?;
    conn.pragma_update(None, "synchronous", "OFF")?;
    schema::create_library(&conn)?;
    let tx = conn.transaction()?;
    let mut counts = Vec::new();
    for p in packs {
        tx.execute(
            "INSERT INTO packs (id, name, date, article_count) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                p.manifest.id,
                p.manifest.name,
                p.manifest.date,
                p.articles.len() as i64
            ],
        )?;
        let mut n = 0;
        for (f, a) in &p.articles {
            let license = normalize_license(&a.license)?;
            let full;
            let body = if p.bodies {
                &a.body
            } else {
                let text = std::fs::read_to_string(f)
                    .with_context(|| format!("reading {}", f.display()))?;
                full = parse_article(&text).with_context(|| format!("in {}", f.display()))?;
                if full.id != a.id {
                    bail!("{} changed while the library was built", f.display());
                }
                &full.body
            };
            let passages = crate::chunk::chunk_annotated(body);
            n += passages.len();
            schema::insert_article(
                &tx,
                &schema::ArticleRow {
                    id: &a.id,
                    pack: Some(&p.manifest.id),
                    title: &a.title,
                    source_url: Some(&a.source_url),
                    license: Some(&license),
                    credit: a.credit.as_deref(),
                    origin: schema::ORIGIN_LIBRARY,
                    weight: article_weight(a),
                    category: a.category.as_deref(),
                    original: a.original.as_deref(),
                },
                &passages,
            )?;
        }
        counts.push(n);
    }
    schema::fill_browse_counts(&tx)?;
    // Read by `Library::open` instead of counting 11 million rows from the stick.
    tx.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('passage_count', ?1)",
        [counts.iter().sum::<usize>().to_string()],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('built_at', ?1)",
        [chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)],
    )?;
    tx.commit()?;
    conn.execute_batch("INSERT INTO passages_fts(passages_fts) VALUES ('optimize'); VACUUM;")?;
    conn.pragma_update(None, "journal_mode", "DELETE")?;
    drop(conn);
    Ok(counts)
}

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// `LICENSES.md`: notices, then every article with its license, credit, and URL.
pub fn licenses_md(packs: &[PackSource]) -> String {
    licenses_md_with(packs, LICENSE_LIST_INLINE_MAX)
}

/// [`licenses_md`] where packs with more than `inline_max` articles only point to
/// their own list ([`pack_license_file`]). Only the [`REQUIRED_PACK`] is listed here;
/// every other pack has its own file ([`write_licenses`]).
pub fn licenses_md_with(packs: &[PackSource], inline_max: usize) -> String {
    let required: Vec<&PackSource> = packs
        .iter()
        .filter(|p| !is_addon_pack(&p.manifest))
        .collect();
    let mut s = String::from(
        "# Library licenses\n\n\
         The Prep Stick library is a separate collection from the Prep Stick app. \
         The app is licensed under the MIT License; the library content keeps the licenses listed here. \
         Each article below lists its license, its required credit line, and its original source URL. \
         Each pack added to the stick on its own lists its articles in its own `LICENSES-<pack>.md` next to this file, \
         and the About page shows those lists after this one.\n\n\
         Library articles were converted from their original web pages to markdown text and split into passages for search. \
         Links and page navigation were removed. Pictures were removed too, except the ones listed under \"Original files and pictures\" below.\n",
    );
    s.push_str(&notices_md(&required));
    for p in required.iter().copied() {
        s.push_str(&format!(
            "\n## Pack: {} ({}, {})\n",
            p.manifest.name, p.manifest.id, p.manifest.date
        ));
        if p.articles.len() > inline_max {
            s.push_str(&format!(
                "\nThis pack has {} articles. The list of every article with its license, credit line, and source URL is in `{}` next to this file. Each article's credit line is also shown with it in the app.\n",
                p.articles.len(),
                pack_license_file(&p.manifest)
            ));
            continue;
        }
        let mut buf = Vec::new();
        // Writing to a Vec cannot fail.
        let _ = write_article_table(&mut buf, p);
        s.push_str(&String::from_utf8_lossy(&buf));
    }
    s.push_str(&files_md(&required));
    s
}

/// The `## Notices` section for the licenses these packs' articles use (empty when
/// they have none).
fn notices_md(packs: &[&PackSource]) -> String {
    let all: Vec<&SourceArticle> = packs
        .iter()
        .flat_map(|p| p.articles.iter().map(|(_, a)| a))
        .collect();
    let licenses: Vec<String> = all
        .iter()
        .filter_map(|a| normalize_license(&a.license).ok())
        .collect();
    let any_sa = licenses.iter().any(|l| is_share_alike(l));
    let any_by = licenses
        .iter()
        .any(|l| l.starts_with("CC-BY-") && !is_share_alike(l));
    let any_pd = licenses
        .iter()
        .any(|l| l == "public-domain" || l == "CC0-1.0");
    let any_medline = all
        .iter()
        .any(|a| host_is(&host_and_path(&a.source_url).0, "medlineplus.gov"));
    if !(any_sa || any_by || any_pd || any_medline) {
        return String::new();
    }
    let mut s = String::from("\n## Notices\n\n");
    if any_pd {
        s.push_str(
            "- **Public domain.** Works of the United States federal government are not subject to copyright in the United States (17 U.S.C. 105). \
             Articles marked public-domain may be copied and shared freely. Third-party material on the original pages is not included on purpose; see \"Original files and pictures\" for the files that are.\n",
        );
    }
    if any_medline {
        s.push_str(
            "- **MedlinePlus.** Articles from MedlinePlus carry the credit line \"Courtesy of MedlinePlus from the National Library of Medicine\". \
             Their inclusion does not mean the National Library of Medicine endorses Prep Stick.\n",
        );
    }
    if any_sa {
        s.push_str(
            "- **CC BY-SA.** Articles marked CC-BY-SA are licensed under the Creative Commons Attribution-ShareAlike license \
             (https://creativecommons.org/licenses/by-sa/4.0/ for version 4.0, https://creativecommons.org/licenses/by-sa/3.0/ for version 3.0). \
             You may copy, share, and adapt them, including for commercial use, as long as you credit the authors as shown below, \
             link to the license, say what changed, and release any adapted version under the same license. \
             This notice and the credit lines apply to the library pack only, not to the Prep Stick app.\n",
        );
    }
    if any_by {
        s.push_str(
            "- **CC BY.** Articles marked CC-BY are licensed under the Creative Commons Attribution license \
             (https://creativecommons.org/licenses/by/4.0/). Credit the authors as shown below when you share them.\n",
        );
    }
    s
}

/// File name of a large pack's article list (see [`LICENSE_LIST_INLINE_MAX`]).
pub fn pack_license_file(m: &PackManifest) -> String {
    format!("LICENSES-{}.md", m.id)
}

/// The per-article license table of one pack.
fn write_article_table(w: &mut impl std::io::Write, p: &PackSource) -> std::io::Result<()> {
    writeln!(
        w,
        "\n| Article | License | Credit | Source |\n|---|---|---|---|"
    )?;
    for (_, a) in &p.articles {
        let lic = normalize_license(&a.license).unwrap_or_else(|_| a.license.clone());
        writeln!(
            w,
            "| {} | {} | {} | {} |",
            md_cell(&a.title),
            md_cell(&lic),
            md_cell(a.credit.as_deref().unwrap_or("")),
            md_cell(&a.source_url)
        )?;
    }
    Ok(())
}

/// The quoted source URL of a picture marker (`![alt](images/x.png "<url>")`).
fn image_source(block: &str) -> Option<String> {
    // After the link target's "](", so quotes in the alt text do not count.
    let t = block.trim();
    let link = t.find("](")? + 2;
    let start = t[link..].find(" \"")? + link + 2;
    let end = t[start..].find('"')? + start;
    Some(t[start..end].to_string())
}

#[cfg(test)]
mod image_source_tests {
    #[test]
    fn source_url_ignores_quotes_in_alt_text() {
        assert_eq!(
            super::image_source(r#"![A "quoted" spray](images/a.jpg "https://www.cdc.gov/a.jpg")"#)
                .as_deref(),
            Some("https://www.cdc.gov/a.jpg")
        );
        assert_eq!(super::image_source("![x](images/a.jpg)"), None);
    }
}

/// `LICENSES.md` section listing every original file and picture kept in a pack.
fn files_md(packs: &[&PackSource]) -> String {
    let mut s = String::new();
    for p in packs {
        let mut originals: Vec<(String, String, String)> = Vec::new();
        let mut images: Vec<(String, String, String)> = Vec::new();
        let mut seen = HashSet::new();
        for (_, a) in &p.articles {
            if let Some(o) = &a.original
                && seen.insert(o.clone())
            {
                originals.push((
                    o.clone(),
                    a.source_url.clone(),
                    a.credit.clone().unwrap_or_default(),
                ));
            }
            for block in a.body.split("\n\n") {
                if let Some((path, _)) = crate::chunk::image_marker(block)
                    && seen.insert(path.clone())
                {
                    images.push((
                        path,
                        image_source(block).unwrap_or_default(),
                        a.source_url.clone(),
                    ));
                }
            }
        }
        if originals.is_empty() && images.is_empty() {
            continue;
        }
        s.push_str(&format!(
            "\n## Original files and pictures: {} ({}, {})\n\n\
             These files are kept as published by their source, a US federal agency (public domain in the US, 17 U.S.C. 105). \
             Chapters the library leaves out are cut from the PDF too. Paths are relative to `packs/{}-{}/`.\n",
            p.manifest.name, p.manifest.id, p.manifest.date, p.manifest.id, p.manifest.date
        ));
        if !originals.is_empty() {
            s.push_str("\n| Original file | Source | Credit |\n|---|---|---|\n");
            for (f, url, credit) in &originals {
                s.push_str(&format!(
                    "| {} | {} | {} |\n",
                    md_cell(f),
                    md_cell(url),
                    md_cell(credit)
                ));
            }
        }
        if !images.is_empty() {
            s.push_str("\n| Picture | Image source | Page |\n|---|---|---|\n");
            for (f, src, page) in &images {
                s.push_str(&format!(
                    "| {} | {} | {} |\n",
                    md_cell(f),
                    md_cell(src),
                    md_cell(page)
                ));
            }
        }
    }
    s
}

/// The fetchers for each upstream source live in `tools/library-build` (`library-build
/// fetch <source>`); they write pack folders in the input format above. Sources,
/// licenses, and what was skipped are listed in `docs/library-sources.md`. Nothing in
/// this crate touches the network.
pub mod fetchers {}

#[cfg(test)]
mod tests {
    use super::*;

    fn article(url: &str, license: &str, credit: Option<&str>) -> SourceArticle {
        SourceArticle {
            id: "x".into(),
            title: "X".into(),
            source_url: url.into(),
            license: license.into(),
            credit: credit.map(Into::into),
            pack: None,
            weight: None,
            category: None,
            original: None,
            body: "Text.".into(),
        }
    }

    #[test]
    fn excluded_sources_are_refused() {
        for url in [
            "https://medlineplus.gov/ency/article/000001.htm",
            "https://medlineplus.gov/druginfo/meds/a682878.html",
            "https://www.ashp.org/drug",
            "https://www.wikihow.com/Purify-Water",
            "https://es.wikihow.com/x",
            "https://www.ifixit.com/Guide/1",
            "https://www.appropedia.org/Solar",
            "https://library.kiwix.org/zimgit-water",
        ] {
            let a = article(url, "public-domain", Some("MedlinePlus"));
            assert!(validate_article(&a).is_err(), "{url}");
            assert!(
                check_exclusions(&a)
                    .unwrap_err()
                    .to_string()
                    .contains("excluded"),
                "{url}"
            );
        }
    }

    #[test]
    fn nc_licenses_are_refused() {
        for lic in [
            "CC-BY-NC-SA-4.0",
            "cc by-nc 3.0",
            "CC-BY-NC-ND-4.0",
            "NonCommercial",
        ] {
            assert!(is_non_commercial(lic), "{lic}");
            let a = article("https://example.org/a", lic, Some("x"));
            assert!(check_exclusions(&a).is_err(), "{lic}");
        }
        assert!(!is_non_commercial("public-domain"));
        assert!(!is_non_commercial("CC-BY-SA-4.0"));
        assert!(!is_non_commercial("Defence"));
    }

    #[test]
    fn allowed_sources_pass() {
        validate_article(&article(
            "https://www.ready.gov/water",
            "public-domain",
            None,
        ))
        .unwrap();
        validate_article(&article(
            "https://medlineplus.gov/carbonmonoxidepoisoning.html",
            "public-domain",
            Some("Courtesy of MedlinePlus from the National Library of Medicine"),
        ))
        .unwrap();
        validate_article(&article(
            "https://en.wikipedia.org/wiki/Water",
            "CC-BY-SA-4.0",
            Some("Wikipedia contributors"),
        ))
        .unwrap();
    }

    #[test]
    fn credit_rules() {
        assert!(
            validate_article(&article(
                "https://medlineplus.gov/x.html",
                "public-domain",
                None
            ))
            .is_err()
        );
        assert!(
            validate_article(&article(
                "https://en.wikipedia.org/wiki/W",
                "CC-BY-SA-4.0",
                None
            ))
            .is_err()
        );
    }

    #[test]
    fn license_normalization() {
        assert_eq!(normalize_license("Public Domain").unwrap(), "public-domain");
        assert_eq!(normalize_license("cc-by-sa-4.0").unwrap(), "CC-BY-SA-4.0");
        assert_eq!(normalize_license("CC BY 4.0").unwrap(), "CC-BY-4.0");
        assert!(normalize_license("CC-BY-ND-4.0").is_err());
        assert!(normalize_license("All rights reserved").is_err());
    }

    #[test]
    fn weights_default_by_source() {
        let gov = article("https://www.cdc.gov/x", "public-domain", None);
        let wiki = article("https://en.wikipedia.org/wiki/W", "CC-BY-SA-4.0", Some("c"));
        assert_eq!(article_weight(&gov), schema::WEIGHT_OFFICIAL);
        assert_eq!(article_weight(&wiki), schema::WEIGHT_DEFAULT);
        let mut w = wiki.clone();
        w.weight = Some(2.0);
        assert_eq!(article_weight(&w), 2.0);
    }

    #[test]
    fn parses_front_matter() {
        let a = parse_article(
            "---\nid: ready-gov-water\ntitle: \"Water: storage\"\nsource_url: https://www.ready.gov/water\nlicense: public-domain\nweight: 1.5\n---\n\n# Water\n\nBody.\n",
        )
        .unwrap();
        assert_eq!(a.id, "ready-gov-water");
        assert_eq!(a.title, "Water: storage");
        assert_eq!(clean_title("\"Aquifex aeolicus\""), "Aquifex aeolicus");
        assert_eq!(clean_title("\"\"Tropheryma\"\""), "Tropheryma");
        assert_eq!(clean_title("\u{201C}Quoted\u{201D}"), "Quoted");
        assert_eq!(
            clean_title("'The All-Species Living Tree' Project"),
            "'The All-Species Living Tree' Project"
        );
        assert_eq!(clean_title("\"A\" and \"B\""), "\"A\" and \"B\"");
        assert_eq!(clean_title("\"\""), "\"\"");
        assert_eq!(a.weight, Some(1.5));
        assert_eq!(a.credit, None);
        assert_eq!(a.body, "# Water\n\nBody.\n");
        assert!(parse_article("# no front matter").is_err());
        assert!(parse_article("---\nid: a\n").is_err());
        assert!(
            parse_article("---\nid: a\ntitle: b\n---\nx")
                .unwrap_err()
                .to_string()
                .contains("source_url")
        );
    }

    #[test]
    fn parses_pack_toml() {
        let p = parse_pack_toml("# c\nid = \"seed\"\nname = \"Seed\"\ndate = \"2026-11-05\"\n")
            .unwrap();
        assert_eq!(p.id, "seed");
        assert!(parse_pack_toml("id = seed").is_err());
    }

    #[test]
    fn load_pack_skips_appledouble_and_ds_store() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        std::fs::write(
            p.join("pack.toml"),
            "id = \"t\"\nname = \"T\"\ndate = \"2026-11-05\"\n",
        )
        .unwrap();
        std::fs::write(
            p.join("water.md"),
            "---\nid: water\ntitle: Water\nsource_url: https://www.ready.gov/water\nlicense: public-domain\n---\nStore water.\n",
        )
        .unwrap();
        std::fs::write(p.join("._water.md"), b"\x00\x05\x16\x07Mac OS X").unwrap();
        std::fs::write(p.join("._pack.toml"), b"\x00\x05\x16\x07").unwrap();
        std::fs::write(p.join(".DS_Store"), b"\x00\x00\x00\x01Bud1").unwrap();
        let pack = load_pack(p).unwrap();
        assert_eq!(pack.articles.len(), 1);
        assert_eq!(pack.articles[0].1.id, "water");
    }

    #[test]
    fn slugs_and_reserved_prefix() {
        let mut a = article("https://www.ready.gov/water", "public-domain", None);
        a.id = "Bad Id".into();
        assert!(validate_article(&a).is_err());
        a.id = "doc-123".into();
        assert!(validate_article(&a).is_err());
    }
}
