//! A stick image (`make-stick.sh --out DIR`): its files, sorted into components, and the
//! launchers to put at the start of a full update file.
//!
//! Components (`docs/decisions/2026-11-16-update-file-components.md`):
//!
//! | Component | Required | Files |
//! |---|---|---|
//! | `app` | yes | everything not listed below: launchers, engines, licenses, `README.txt`, `models/manifest.json`, the embedding and speech models, map attribution |
//! | `model-standard` | yes | each chat model below the Large tier and its vision projector |
//! | `large-model` | no | each Large tier chat model and its projector |
//! | `library-essentials` | yes | the `essentials` pack and the library-wide files (`LICENSES.md`, which credits the `essentials` pack only, and `hazards.json`) |
//! | `wikipedia-full` | no | the `wikipedia-full` pack |
//! | `pack-<id>` | no | any other pack: `library/index/<id>.*`, `library/packs/<folder>/`, `library/LICENSES-<id>.md` (its credits, required) |
//! | `map-<region>` | no, unless the region is the overview (`"overview": true`) | `maps/<kind>-<region>.<ext>` for each `maps/region-<region>.json` |
//! | `fallback` | yes | `Read Without the App/` |
//!
//! `--required <id>` makes an optional component required (it then goes in the full file).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use prepstick_common::release::{GENERATED_PATHS, is_safe_path};
use prepstick_common::{Manifest, StickInfo};
use prepstick_update::builder::LauncherSource;
use sha2::{Digest, Sha256};

/// The fallback folder at the stick root (I4).
pub const FALLBACK_DIR: &str = "Read Without the App";

/// Top-level folders that are never part of a release.
const SKIP_TOP: [&str; 9] = [
    "data",
    "backups",
    ".update",
    "updates",
    ".fseventsd",
    ".Spotlight-V100",
    ".Trashes",
    "System Volume Information",
    "$RECYCLE.BIN",
];

/// One file of the image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageFile {
    /// Stick path, `/` separated.
    pub path: String,
    pub abs: PathBuf,
    pub bytes: u64,
    /// Hex SHA-256, filled by [`Image::hash`].
    pub sha256: String,
}

/// A component found in the image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageComponent {
    pub id: String,
    pub required: bool,
    pub title: Option<String>,
    /// For optional components: the add-on version (a pack's date, a region's build date,
    /// the Large model's id).
    pub version: Option<String>,
    pub files: Vec<ImageFile>,
}

impl ImageComponent {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

/// A stick image, read.
#[derive(Debug)]
pub struct Image {
    pub root: PathBuf,
    /// `VERSION` line 1.
    pub version: String,
    /// `VERSION` line 2 (`YYYY-MM-DD`).
    pub built: String,
    /// In a fixed order: `app`, `model-standard`, `library-essentials`, `fallback`, then
    /// the others by id.
    pub components: Vec<ImageComponent>,
    pub launchers: Vec<LauncherSource>,
    pub manifest: Option<Manifest>,
}

impl Image {
    pub fn component(&self, id: &str) -> Option<&ImageComponent> {
        self.components.iter().find(|c| c.id == id)
    }

    pub fn required(&self) -> impl Iterator<Item = &ImageComponent> {
        self.components.iter().filter(|c| c.required)
    }

    pub fn optional(&self) -> impl Iterator<Item = &ImageComponent> {
        self.components.iter().filter(|c| !c.required)
    }

    /// Hash every file (`only` filters components; `None` is all). With `check_sums`,
    /// each hash must equal the image's `SHA256SUMS` line for the file, if it has one.
    pub fn hash(&mut self, only: Option<&BTreeSet<String>>, check_sums: bool) -> Result<()> {
        let sums = if check_sums {
            fs::read_to_string(self.root.join("SHA256SUMS"))
                .map(|t| prepstick_common::release::parse_sums(&t))
                .unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        let total: u64 = self
            .components
            .iter()
            .filter(|c| only.is_none_or(|o| o.contains(&c.id)))
            .map(ImageComponent::bytes)
            .sum();
        let mut done = 0u64;
        let mut last_report = 0u64;
        for c in &mut self.components {
            if only.is_some_and(|o| !o.contains(&c.id)) {
                continue;
            }
            for f in &mut c.files {
                f.sha256 = sha256_file(&f.abs)?;
                if let Some(want) = sums.get(&f.path)
                    && want != &f.sha256
                {
                    bail!(
                        "{} does not match the image's SHA256SUMS. The image changed after \
                         make-stick.sh; build it again or run scripts/stick-sums.sh",
                        f.path
                    );
                }
                done += f.bytes;
                if done - last_report >= 1 << 30 {
                    last_report = done;
                    eprintln!("   hashed {} of {}", gb(done), gb(total));
                }
            }
        }
        Ok(())
    }
}

pub fn gb(n: u64) -> String {
    format!("{:.2} GB", n as f64 / 1e9)
}

pub fn sha256_file(p: &Path) -> Result<String> {
    let mut f = File::open(p).with_context(|| format!("cannot read {}", p.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Every regular file under `root` that a release may carry, sorted by path.
fn walk(root: &Path) -> Result<Vec<ImageFile>> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).with_context(|| format!("cannot list {}", d.display()))? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let abs = e.path();
            let rel = abs
                .strip_prefix(root)
                .expect("under root")
                .to_string_lossy()
                .replace('\\', "/");
            let top = d == root;
            if name.starts_with("._") || name == ".DS_Store" {
                continue;
            }
            if top && SKIP_TOP.contains(&name.as_str()) {
                continue;
            }
            let t = e.file_type()?;
            if t.is_symlink() {
                bail!("{rel} is a symbolic link; exFAT sticks can't hold links");
            }
            if t.is_dir() {
                stack.push(abs);
                continue;
            }
            if !t.is_file() {
                bail!("{rel} is not a regular file");
            }
            if top && GENERATED_PATHS.contains(&name.as_str()) {
                continue;
            }
            if name
                .to_ascii_lowercase()
                .ends_with(&format!(".{}", prepstick_update::format::EXTENSION))
            {
                continue;
            }
            if !is_safe_path(&rel) {
                bail!("{rel:?} can't be a stick path (characters exFAT or Windows refuse)");
            }
            let bytes = e.metadata()?.len();
            out.push(ImageFile {
                path: rel,
                abs,
                bytes,
                sha256: String::new(),
            });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

/// A library pack on the image.
#[derive(Debug, Clone)]
struct Pack {
    id: String,
    folder: String,
    name: Option<String>,
    date: Option<String>,
}

/// `key = "value"` from a simple TOML file (`pack.toml` has only such lines).
fn toml_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
    })
}

fn packs(root: &Path) -> Result<Vec<Pack>> {
    let dir = root.join("library/packs");
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&dir) else {
        return Ok(out);
    };
    for e in rd {
        let e = e?;
        if !e.file_type()?.is_dir() {
            continue;
        }
        let folder = e.file_name().to_string_lossy().into_owned();
        if folder.starts_with('.') {
            continue;
        }
        let toml = fs::read_to_string(e.path().join("pack.toml")).unwrap_or_default();
        let id = toml_value(&toml, "id").unwrap_or_else(|| {
            // `<id>-YYYY-MM-DD`, as library-build names pack folders.
            match folder.len().checked_sub(11) {
                Some(cut) if folder.as_bytes()[cut] == b'-' => folder[..cut].to_string(),
                _ => folder.clone(),
            }
        });
        out.push(Pack {
            id,
            name: toml_value(&toml, "name"),
            date: toml_value(&toml, "date"),
            folder,
        });
    }
    Ok(out)
}

/// A map region on the image.
#[derive(Debug, Clone)]
struct Region {
    id: String,
    name: Option<String>,
    built: Option<String>,
    overview: bool,
}

fn regions(root: &Path) -> Result<Vec<Region>> {
    let dir = root.join("maps");
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&dir) else {
        return Ok(out);
    };
    for e in rd {
        let name = e?.file_name().to_string_lossy().into_owned();
        let Some(id) = name
            .strip_prefix("region-")
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        if id.is_empty() || name.starts_with("._") {
            continue;
        }
        let text = fs::read(dir.join(&name))?;
        let v: serde_json::Value =
            serde_json::from_slice(&text).with_context(|| format!("maps/{name} is not JSON"))?;
        out.push(Region {
            id: id.to_string(),
            name: v.get("name").and_then(|x| x.as_str()).map(str::to_string),
            built: v.get("built").and_then(|x| x.as_str()).map(str::to_string),
            overview: v.get("overview").and_then(|x| x.as_bool()) == Some(true),
        });
    }
    // Longest id first, so `map-nc-west` wins over `map-nc` for `basemap-nc-west.pmtiles`.
    out.sort_by(|a, b| b.id.len().cmp(&a.id.len()).then(a.id.cmp(&b.id)));
    Ok(out)
}

pub fn pack_component_id(pack: &str) -> String {
    match pack {
        "essentials" => "library-essentials".into(),
        "wikipedia-full" => "wikipedia-full".into(),
        other => format!("pack-{other}"),
    }
}

/// Mach-O CPU types (`<mach/machine.h>`).
const CPU_TYPE_X86_64: u32 = 0x0100_0007;
const CPU_TYPE_ARM64: u32 = 0x0100_000c;

/// The macOS platforms a Mach-O file runs on: `macos-aarch64`, `macos-x86_64`, or both
/// for a universal file.
pub fn macho_platforms(path: &Path) -> io::Result<Vec<String>> {
    let mut f = File::open(path)?;
    let mut head = [0u8; 8];
    f.read_exact(&mut head)?;
    let be = u32::from_be_bytes(head[..4].try_into().unwrap());
    let name = |cpu: u32| match cpu {
        CPU_TYPE_ARM64 => Some("macos-aarch64".to_string()),
        CPU_TYPE_X86_64 => Some("macos-x86_64".to_string()),
        _ => None,
    };
    let mut out = Vec::new();
    match be {
        // FAT_MAGIC / FAT_MAGIC_64: big-endian arch list.
        0xcafe_babe | 0xcafe_babf => {
            let n = u32::from_be_bytes(head[4..8].try_into().unwrap()).min(16);
            let entry = if be == 0xcafe_babe { 20 } else { 32 };
            let mut table = vec![0u8; n as usize * entry];
            f.read_exact(&mut table)?;
            for e in table.chunks(entry) {
                if let Some(p) = name(u32::from_be_bytes(e[..4].try_into().unwrap())) {
                    out.push(p);
                }
            }
        }
        // MH_MAGIC_64, stored little-endian on both Apple CPUs.
        0xcffa_edfe => {
            if let Some(p) = name(u32::from_le_bytes(head[4..8].try_into().unwrap())) {
                out.push(p);
            }
        }
        _ => {}
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// Where each OS's launcher sits on a stick image (`scripts/make-stick.sh`).
fn find_launchers(root: &Path) -> Result<Vec<LauncherSource>> {
    let mut out = Vec::new();
    let mac = root.join("Prep Stick.app/Contents/MacOS/prepstick");
    if mac.is_file() {
        let platforms = macho_platforms(&mac)?;
        if platforms.is_empty() {
            bail!(
                "{} is not a macOS program for arm64 or x86_64",
                mac.display()
            );
        }
        for p in platforms {
            out.push(LauncherSource {
                platform: p,
                name: "prepstick".into(),
                source: mac.clone(),
            });
        }
    }
    let linux = root.join("bin/linux-x64/prepstick");
    if linux.is_file() {
        out.push(LauncherSource {
            platform: "linux-x86_64".into(),
            name: "prepstick".into(),
            source: linux,
        });
    }
    let win = root.join("Start Prep Stick.exe");
    if win.is_file() {
        out.push(LauncherSource {
            platform: "windows-x86_64".into(),
            name: "prepstick.exe".into(),
            source: win,
        });
    }
    Ok(out)
}

/// Every platform a release launcher must exist for.
pub const ALL_PLATFORMS: [&str; 4] = [
    "macos-aarch64",
    "macos-x86_64",
    "linux-x86_64",
    "windows-x86_64",
];

/// Read the stick image at `root`. `required` lists optional component ids to treat as
/// required.
pub fn read_image(root: &Path, required: &BTreeSet<String>) -> Result<Image> {
    let root = fs::canonicalize(root).with_context(|| format!("no image at {}", root.display()))?;
    let version_text = fs::read_to_string(root.join("VERSION"))
        .with_context(|| format!("{} has no VERSION (not a stick image?)", root.display()))?;
    let info = StickInfo::parse(&version_text).context("VERSION is not valid")?;
    let built = info
        .built
        .clone()
        .context("VERSION has no build date on line 2")?;
    let manifest_path = root.join("models/manifest.json");
    let manifest = if manifest_path.is_file() {
        Some(Manifest::load(&manifest_path)?)
    } else {
        None
    };
    let packs = packs(&root)?;
    let regions = regions(&root)?;

    // Model files by component.
    let mut model_comp: BTreeMap<String, &'static str> = BTreeMap::new();
    let mut large_ids = Vec::new();
    let mut large_names = Vec::new();
    if let Some(m) = &manifest {
        for e in &m.models {
            let comp = if e.tier == prepstick_common::Tier::Large {
                large_ids.push(e.id.clone());
                large_names.push(e.display_name.clone());
                "large-model"
            } else {
                "model-standard"
            };
            let mut files = vec![e.file.clone()];
            if let Some(p) = &e.mmproj {
                files.push(p.file.clone());
            }
            for f in files {
                // A file shared with a standard model stays required.
                let entry = model_comp.entry(format!("models/{f}")).or_insert(comp);
                if comp == "model-standard" {
                    *entry = comp;
                }
            }
        }
    }

    let mut by_id: BTreeMap<String, ImageComponent> = BTreeMap::new();
    for f in walk(&root)? {
        let id = classify(&f.path, &model_comp, &packs, &regions)?;
        by_id
            .entry(id.clone())
            .or_insert_with(|| ImageComponent {
                id,
                required: true,
                title: None,
                version: None,
                files: Vec::new(),
            })
            .files
            .push(f);
    }

    // Required flag, titles and versions.
    for (id, c) in &mut by_id {
        if id == "large-model" {
            c.required = false;
            c.title = Some(format!("Large model ({})", large_names.join(", ")));
            c.version = Some(large_ids.join("+"));
        } else if let Some(p) = packs.iter().find(|p| &pack_component_id(&p.id) == id)
            && id != "library-essentials"
        {
            c.required = false;
            c.title = p.name.clone();
            c.version = Some(p.date.clone().unwrap_or_else(|| built.clone()));
        } else if let Some(r) = id
            .strip_prefix("map-")
            .and_then(|rid| regions.iter().find(|r| r.id == rid))
        {
            c.required = r.overview;
            c.title = r.name.clone().map(|n| format!("Map: {n}"));
            if !r.overview {
                c.version = Some(r.built.clone().unwrap_or_else(|| built.clone()));
            }
        }
    }
    // An add-on pack carries its credits in its own list, so a stick that gets it as an
    // add-on lists it (docs/decisions/2026-11-16-addon-pack-credits-in-own-file.md).
    for p in packs.iter().filter(|p| p.id != "essentials") {
        let list = format!("library/LICENSES-{}.md", p.id);
        let comp = pack_component_id(&p.id);
        let has = by_id
            .get(&comp)
            .is_some_and(|c| c.files.iter().any(|f| f.path == list));
        if !has {
            bail!(
                "pack {} has no {list}: an add-on pack keeps its credits in its own list. \
                 Write the library's lists again (library-build licenses, or make-stick.sh, \
                 which does it for packs without one)",
                p.id
            );
        }
    }
    for id in required {
        match by_id.get_mut(id) {
            Some(c) => c.required = true,
            None => bail!("--required {id}: no such component in the image"),
        }
    }
    for c in by_id.values_mut().filter(|c| c.required) {
        // A required component has the release's version.
        c.version = None;
    }

    let mut components: Vec<ImageComponent> = Vec::new();
    for id in ["app", "model-standard", "library-essentials", "fallback"] {
        if let Some(c) = by_id.remove(id) {
            components.push(c);
        }
    }
    components.extend(by_id.into_values());
    Ok(Image {
        launchers: find_launchers(&root)?,
        root,
        version: info.version,
        built,
        components,
        manifest,
    })
}

fn classify(
    path: &str,
    models: &BTreeMap<String, &'static str>,
    packs: &[Pack],
    regions: &[Region],
) -> Result<String> {
    if path.starts_with(&format!("{FALLBACK_DIR}/")) {
        return Ok("fallback".into());
    }
    if let Some(c) = models.get(path) {
        return Ok((*c).into());
    }
    if let Some(name) = path.strip_prefix("library/index/") {
        if name == "library.sqlite" || name == "vectors.bin" {
            bail!(
                "library/index/{name} is the older single index. Update files carry one \
                 index per pack (docs/decisions/2026-11-15-library-index-per-pack.md); \
                 build the image again with make-stick.sh"
            );
        }
        let stem = name
            .strip_suffix(".vectors.bin")
            .or_else(|| name.strip_suffix(".sqlite"))
            .or_else(|| name.strip_suffix(".sqlite-wal"))
            .or_else(|| name.strip_suffix(".sqlite-shm"));
        if let Some(p) = stem.and_then(|s| packs.iter().find(|p| p.id == s)) {
            return Ok(pack_component_id(&p.id));
        }
        bail!("library/index/{name} belongs to no pack in library/packs/");
    }
    if let Some(rest) = path.strip_prefix("library/packs/") {
        let folder = rest.split('/').next().unwrap_or_default();
        if let Some(p) = packs.iter().find(|p| p.folder == folder) {
            return Ok(pack_component_id(&p.id));
        }
    }
    if let Some(name) = path.strip_prefix("library/") {
        if let Some(pid) = name
            .strip_prefix("LICENSES-")
            .and_then(|n| n.strip_suffix(".md"))
            && let Some(p) = packs.iter().find(|p| p.id == pid)
        {
            return Ok(pack_component_id(&p.id));
        }
        return Ok("library-essentials".into());
    }
    if let Some(name) = path.strip_prefix("maps/")
        && !name.contains('/')
    {
        let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
        for r in regions {
            if let Some(kind) = stem.strip_suffix(&format!("-{}", r.id))
                && !kind.is_empty()
            {
                return Ok(format!("map-{}", r.id));
            }
        }
    }
    Ok("app".into())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A thin arm64 Mach-O header, then padding.
    pub fn macho_arm64() -> Vec<u8> {
        let mut b = vec![0xcf, 0xfa, 0xed, 0xfe];
        b.extend_from_slice(&CPU_TYPE_ARM64.to_le_bytes());
        b.extend_from_slice(&[0u8; 64]);
        b
    }

    /// A universal (fat) header for x86_64 and arm64.
    pub fn macho_universal() -> Vec<u8> {
        let mut b = 0xcafe_babe_u32.to_be_bytes().to_vec();
        b.extend_from_slice(&2u32.to_be_bytes());
        for cpu in [CPU_TYPE_X86_64, CPU_TYPE_ARM64] {
            b.extend_from_slice(&cpu.to_be_bytes());
            b.extend_from_slice(&[0u8; 16]);
        }
        b.extend_from_slice(&[0u8; 64]);
        b
    }

    #[test]
    fn reads_macho_platforms() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("m");
        fs::write(&p, macho_universal()).unwrap();
        assert_eq!(
            macho_platforms(&p).unwrap(),
            ["macos-aarch64", "macos-x86_64"]
        );
        fs::write(&p, macho_arm64()).unwrap();
        assert_eq!(macho_platforms(&p).unwrap(), ["macos-aarch64"]);
        fs::write(&p, b"#!/bin/sh\necho hi\n").unwrap();
        assert!(macho_platforms(&p).unwrap().is_empty());
    }

    #[test]
    fn sorts_paths_into_components() {
        let models: BTreeMap<String, &'static str> = [
            ("models/big.gguf".to_string(), "large-model"),
            ("models/small.gguf".to_string(), "model-standard"),
        ]
        .into();
        let packs = vec![
            Pack {
                id: "essentials".into(),
                folder: "essentials-2026-11-14".into(),
                name: None,
                date: None,
            },
            Pack {
                id: "self-reliance".into(),
                folder: "self-reliance-2026-11-16".into(),
                name: None,
                date: None,
            },
        ];
        let regions = vec![
            Region {
                id: "nc-west".into(),
                name: None,
                built: None,
                overview: false,
            },
            Region {
                id: "nc".into(),
                name: None,
                built: None,
                overview: false,
            },
        ];
        let c = |p: &str| classify(p, &models, &packs, &regions).unwrap();
        assert_eq!(c("models/big.gguf"), "large-model");
        assert_eq!(c("models/small.gguf"), "model-standard");
        assert_eq!(c("models/manifest.json"), "app");
        assert_eq!(c("library/index/essentials.sqlite"), "library-essentials");
        assert_eq!(
            c("library/index/self-reliance.vectors.bin"),
            "pack-self-reliance"
        );
        assert_eq!(
            c("library/packs/self-reliance-2026-11-16/pack.toml"),
            "pack-self-reliance"
        );
        assert_eq!(c("library/LICENSES-self-reliance.md"), "pack-self-reliance");
        assert_eq!(c("library/LICENSES.md"), "library-essentials");
        assert_eq!(c("library/hazards.json"), "library-essentials");
        assert_eq!(c("maps/basemap-nc-west.pmtiles"), "map-nc-west");
        assert_eq!(c("maps/region-nc.json"), "map-nc");
        assert_eq!(c("maps/ATTRIBUTION.md"), "app");
        assert_eq!(c("Read Without the App/index.html"), "fallback");
        assert_eq!(c("bin/linux-x64/prepstick"), "app");
        assert!(classify("library/index/library.sqlite", &models, &packs, &regions).is_err());
        assert!(classify("library/index/nope.sqlite", &models, &packs, &regions).is_err());
    }
}
