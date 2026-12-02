//! `map-build world`: the world overview pack on every stick.
//!
//! - `basemap`: `pmtiles extract` of a pinned Protomaps daily planet build to z8
//!   (`basemap-world.pmtiles`, Protomaps basemap schema). The build's listing in
//!   `builds.json` (size, MD5, BLAKE3, schema version) is saved with the pack, and
//!   the extract's SHA-256 is recorded.
//! - `gazetteer`: GeoNames `cities500` (CC BY 4.0) as FTS5 (`gazetteer-world.sqlite`):
//!   every populated place with 500 or more people, with region and country names.
//! - `manifest`: `region-world.json` with `"schema": "protomaps"` and
//!   `"overview": true`, and `ATTRIBUTION.md`.
//!
//! Downloads go through `curl` (and `pmtiles`, which reads the planet file with
//! HTTP range requests); the app never downloads anything.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};
use clap::{Parser, ValueEnum};
use prepstick_maps::GazetteerWriter;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{fetch, file_size, run};

/// The pinned Protomaps daily build. Daily builds are deleted after a few weeks;
/// the cached extract in the work folder keeps a rebuild possible, and a new pin
/// needs its own decision record.
pub const PROTOMAPS_BUILD: &str = "20261115";
/// Default highest zoom kept from the planet build.
pub const DEFAULT_MAX_ZOOM: u8 = 8;
/// SHA-256 of the extract of [`PROTOMAPS_BUILD`] to [`DEFAULT_MAX_ZOOM`], checked
/// before it is installed. Other builds or zooms are recorded but not checked.
pub const PROTOMAPS_EXTRACT_SHA256: &str =
    "2f60bdc9f2c5bb03437b2cbabbf833df07ddf9c359a10a6f79a454207a10cf94";
pub(crate) const PROTOMAPS_BASE: &str = "https://build.protomaps.com";
pub(crate) const PROTOMAPS_BUILDS: &str = "https://build-metadata.protomaps.dev/builds.json";
pub(crate) const GEONAMES_BASE: &str = "https://download.geonames.org/export/dump";

pub const REGION: &str = "world";
pub const NAME: &str = "World overview";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
enum Step {
    /// Cut the Protomaps planet build to the max zoom (pmtiles extract).
    Basemap,
    /// GeoNames cities500 as an FTS5 gazetteer.
    Gazetteer,
    /// region-world.json and ATTRIBUTION.md.
    Manifest,
}

#[derive(Parser, Debug)]
#[command(
    name = "map-build world",
    about = "Build the world overview map pack (Protomaps to z8, GeoNames place names)"
)]
struct WorldCli {
    /// Protomaps daily build to cut from, as YYYYMMDD.
    #[arg(long, default_value = PROTOMAPS_BUILD)]
    build: String,
    /// Highest zoom kept from the planet build.
    #[arg(long, default_value_t = DEFAULT_MAX_ZOOM)]
    max_zoom: u8,
    /// Output maps folder.
    #[arg(long, default_value = "dev-stick/maps")]
    out: PathBuf,
    /// Downloads and intermediates (gitignored).
    #[arg(long, default_value = "tools/map-build/out")]
    work: PathBuf,
    /// Steps to run, comma separated. Default: all.
    #[arg(long, value_delimiter = ',')]
    steps: Vec<Step>,
    /// Replace files already in the output folder.
    #[arg(long)]
    force: bool,
}

struct World {
    cli: WorldCli,
    dir: PathBuf,
    downloads: PathBuf,
}

/// Run `map-build world ...`; `args` starts with the program name.
pub fn main(args: impl IntoIterator<Item = String>) -> anyhow::Result<()> {
    let cli = WorldCli::parse_from(args);
    if cli.build.len() != 8 || !cli.build.chars().all(|c| c.is_ascii_digit()) {
        bail!("--build is a Protomaps daily build date, YYYYMMDD");
    }
    if !(1..=15).contains(&cli.max_zoom) {
        bail!("--max-zoom is 1 to 15");
    }
    let dir = cli.work.join(REGION);
    let downloads = cli.work.join("downloads").join("geonames");
    std::fs::create_dir_all(&dir)?;
    std::fs::create_dir_all(&downloads)?;
    std::fs::create_dir_all(&cli.out)?;
    let steps = if cli.steps.is_empty() {
        vec![Step::Basemap, Step::Gazetteer, Step::Manifest]
    } else {
        let mut s = cli.steps.clone();
        s.sort();
        s.dedup();
        s
    };
    let w = World {
        cli,
        dir,
        downloads,
    };
    for step in steps {
        eprintln!("== world {step:?}");
        let started = std::time::Instant::now();
        match step {
            Step::Basemap => w.basemap(),
            Step::Gazetteer => w.gazetteer(),
            Step::Manifest => w.manifest(),
        }
        .with_context(|| format!("step {step:?}"))?;
        eprintln!("   {step:?} took {:.1}s", started.elapsed().as_secs_f64());
    }
    Ok(())
}

/// SHA-256 of a file, hex.
pub fn sha256_file(path: &Path) -> anyhow::Result<String> {
    let mut f = std::fs::File::open(path).with_context(|| path.display().to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// A Protomaps build's entry in `builds.json` (size, MD5, BLAKE3, schema version),
/// cached in `dir` as `protomaps-<build>.json`.
pub(crate) fn build_listing(dir: &Path, build: &str) -> anyhow::Result<Value> {
    let key = format!("{build}.pmtiles");
    let cached = dir.join(format!("protomaps-{build}.json"));
    if let Ok(b) = std::fs::read(&cached)
        && let Ok(v) = serde_json::from_slice::<Value>(&b)
    {
        return Ok(v);
    }
    let list = dir.join("builds.json");
    let _ = std::fs::remove_file(&list);
    fetch(PROTOMAPS_BUILDS, &list)?;
    let all: Vec<Value> = serde_json::from_slice(&std::fs::read(&list)?)?;
    let entry = all
        .into_iter()
        .find(|e| e["key"] == key.as_str())
        .with_context(|| {
            format!(
                "Protomaps build {key} is not listed any more (daily builds are deleted after a few weeks); pick a listed one with --build"
            )
        })?;
    std::fs::write(&cached, serde_json::to_vec_pretty(&entry)?)?;
    Ok(entry)
}

/// The pinned extract hash for a build and zoom, when there is one.
fn pinned_extract_sha(build: &str, max_zoom: u8) -> Option<&'static str> {
    (build == PROTOMAPS_BUILD && max_zoom == DEFAULT_MAX_ZOOM).then_some(PROTOMAPS_EXTRACT_SHA256)
}

/// Refuse an extract whose hash differs from the pinned one.
fn check_extract(sha: &str, pinned: Option<&str>, cut: &Path) -> anyhow::Result<()> {
    match pinned {
        Some(want) if want != sha => bail!(
            "the extract {} has SHA-256 {sha}, not the pinned {want}. The cached file may be damaged or the build was cut again upstream: delete it to cut it again, or pass an explicit --build or --max-zoom (a new pin needs a decision record)",
            cut.display()
        ),
        _ => Ok(()),
    }
}

/// Write through a temporary name and a rename, so a stopped write never leaves a
/// half file under the real name.
pub(crate) fn write_atomic(dest: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let part = dest.with_extension("part");
    std::fs::write(&part, bytes).with_context(|| format!("write {}", part.display()))?;
    std::fs::rename(&part, dest)?;
    Ok(())
}

/// Copy into the output folder through a temporary name, so a stopped copy never
/// leaves a half file under the real name.
pub(crate) fn install(src: &Path, dest: &Path) -> anyhow::Result<()> {
    let part = dest.with_extension("part");
    std::fs::copy(src, &part).with_context(|| format!("copy to {}", part.display()))?;
    std::fs::rename(&part, dest)?;
    Ok(())
}

impl World {
    fn work(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    fn out(&self, kind: &str, ext: &str) -> PathBuf {
        self.cli.out.join(format!("{kind}-{REGION}.{ext}"))
    }

    /// Source records, kept across separate step runs (`sources.json`).
    fn record(&self, key: &str, value: Value) -> anyhow::Result<()> {
        let path = self.work("sources.json");
        let mut all: BTreeMap<String, Value> = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        eprintln!("  {key}: {value}");
        all.insert(key.to_string(), value);
        std::fs::write(&path, serde_json::to_vec_pretty(&all)?)?;
        Ok(())
    }
    fn records(&self) -> BTreeMap<String, Value> {
        std::fs::read(self.work("sources.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn refuse_overwrite(&self, dest: &Path) -> anyhow::Result<()> {
        if dest.exists() && !self.cli.force {
            bail!(
                "{} already exists; pass --force to replace it",
                dest.display()
            );
        }
        Ok(())
    }

    /// The build's entry in Protomaps' `builds.json`, cached in the work folder.
    fn build_listing(&self) -> anyhow::Result<Value> {
        build_listing(&self.dir, &self.cli.build)
    }

    fn basemap(&self) -> anyhow::Result<()> {
        let dest = self.out("basemap", "pmtiles");
        self.refuse_overwrite(&dest)?;
        let listing = self.build_listing()?;
        let url = format!("{PROTOMAPS_BASE}/{}.pmtiles", self.cli.build);
        let cut = self.work(&format!(
            "basemap-world-{}-z{}.pmtiles",
            self.cli.build, self.cli.max_zoom
        ));
        if !cut.is_file() {
            let part = cut.with_extension("part");
            run(Command::new("pmtiles")
                .arg("extract")
                .arg(&url)
                .arg(&part)
                .arg(format!("--maxzoom={}", self.cli.max_zoom))
                .arg("--download-threads=4"))?;
            std::fs::rename(&part, &cut)?;
        } else {
            eprintln!("  using the cached extract {}", cut.display());
        }
        let sha = sha256_file(&cut)?;
        check_extract(
            &sha,
            pinned_extract_sha(&self.cli.build, self.cli.max_zoom),
            &cut,
        )?;
        // The region file marks the pack as the overview; it exists before the tiles do.
        self.write_region()?;
        install(&cut, &dest)?;
        self.record_and_write(
            "protomaps",
            json!({
                "build": self.cli.build,
                "url": url,
                "schema_version": listing["version"],
                "planet_bytes": listing["size"],
                "planet_md5_base64": listing["md5sum"],
                "planet_b3sum": listing["b3sum"],
                "uploaded": listing["uploaded"],
                "max_zoom": self.cli.max_zoom,
                "extract_bytes": file_size(&dest),
                "extract_sha256": sha,
            }),
        )
    }

    fn gazetteer(&self) -> anyhow::Result<()> {
        let dest = self.out("gazetteer", "sqlite");
        self.refuse_overwrite(&dest)?;
        let zip = self.downloads.join("cities500.zip");
        let admin1 = self.downloads.join("admin1CodesASCII.txt");
        let countries = self.downloads.join("countryInfo.txt");
        for (name, path) in [
            ("cities500.zip", &zip),
            ("admin1CodesASCII.txt", &admin1),
            ("countryInfo.txt", &countries),
        ] {
            fetch(&format!("{GEONAMES_BASE}/{name}"), path)?;
        }
        let countries = parse_countries(&std::fs::read_to_string(&countries)?);
        let admin1 = parse_admin1(&std::fs::read_to_string(&admin1)?);
        let out = Command::new("unzip")
            .arg("-p")
            .arg(&zip)
            .arg("cities500.txt")
            .output()
            .context("could not start unzip (is it installed?)")?;
        if !out.status.success() {
            bail!("unzip {} failed with {}", zip.display(), out.status);
        }
        let text = String::from_utf8(out.stdout).context("cities500.txt is not UTF-8")?;

        let built = self.work("gazetteer-world.sqlite");
        let g = GazetteerWriter::create(&built)?;
        let mut kinds: BTreeMap<&str, u64> = BTreeMap::new();
        let mut skipped = 0u64;
        for line in text.lines() {
            match parse_city(line, &countries, &admin1) {
                Some(c) => {
                    g.add_place(&c.name, c.kind, c.lat, c.lon, c.importance, Some(&c.area))?;
                    *kinds.entry(c.kind).or_default() += 1;
                }
                None => skipped += 1,
            }
        }
        g.set_meta("region", REGION)?;
        g.set_meta("source", "GeoNames cities500 (CC BY 4.0)")?;
        g.finish()?;
        self.write_region()?;
        install(&built, &dest)?;
        let downloaded = zip.metadata().and_then(|m| m.modified()).ok().map(|t| {
            chrono::DateTime::<chrono::Utc>::from(t)
                .format("%Y-%m-%d")
                .to_string()
        });
        self.record_and_write(
            "geonames",
            json!({
                "file": format!("{GEONAMES_BASE}/cities500.zip"),
                "downloaded": downloaded,
                "zip_sha256": sha256_file(&zip)?,
                "places": kinds.values().sum::<u64>(),
                "kinds": kinds,
                "skipped": skipped,
                "gazetteer_bytes": file_size(&dest),
            }),
        )
    }

    /// Record a source, then rewrite `region-world.json` with it.
    fn record_and_write(&self, key: &str, value: Value) -> anyhow::Result<()> {
        self.record(key, value)?;
        self.write_region().map(|_| ())
    }

    fn manifest(&self) -> anyhow::Result<()> {
        let sizes = self.write_region()?;
        crate::write_attribution(&self.cli.out)?;
        eprintln!(
            "sizes (bytes): {sizes:?}, total {}",
            sizes.values().sum::<u64>()
        );
        Ok(())
    }

    /// `region-world.json` (schema protomaps, overview true), written atomically.
    /// The basemap and gazetteer steps write it before installing their files, so
    /// the world files are never on the stick without it. Returns the sizes listed.
    fn write_region(&self) -> anyhow::Result<BTreeMap<String, u64>> {
        let mut sizes = BTreeMap::new();
        for (kind, ext) in [("basemap", "pmtiles"), ("gazetteer", "sqlite")] {
            let p = self.out(kind, ext);
            if p.is_file() {
                sizes.insert(kind.to_string(), file_size(&p));
            }
        }
        let sources = self.records();
        let build = sources
            .get("protomaps")
            .and_then(|p| p["build"].as_str())
            .unwrap_or(&self.cli.build)
            .to_string();
        let meta = json!({
            "name": NAME,
            "built": chrono::Utc::now().format("%Y-%m-%d").to_string(),
            "schema": prepstick_maps::SCHEMA_PROTOMAPS,
            "overview": true,
            "bbox": [-180.0, -85.051129, 180.0, 85.051129],
            "max_zoom": self.cli.max_zoom,
            "attribution": [
                "© OpenStreetMap contributors",
                format!("Protomaps basemap, build {build}"),
                "GeoNames (CC BY 4.0)",
                "Natural Earth (public domain)",
                "ESA WorldCover 2020 (CC BY 4.0)",
            ],
            "size_bytes": sizes,
            "sources": sources,
        });
        write_atomic(
            &self.out("region", "json"),
            &serde_json::to_vec_pretty(&meta)?,
        )?;
        Ok(sizes)
    }
}

/// The world section of `ATTRIBUTION.md`, from `region-world.json`.
pub fn attribution_section(meta: &Value) -> String {
    let p = &meta["sources"]["protomaps"];
    let build = p["build"].as_str().unwrap_or("unknown");
    let version = p["schema_version"]
        .as_str()
        .map(|v| format!(", basemap schema {v}"))
        .unwrap_or_default();
    let zoom = meta["max_zoom"].as_u64().unwrap_or(8);
    format!(
        "## World overview

- World map (land, water, borders, towns, and main roads to zoom level {zoom}): the Protomaps basemap, daily build {build}{version}, https://protomaps.com. Made from OpenStreetMap data, © OpenStreetMap contributors, available under the Open Database License (ODbL) 1.0, https://opendatacommons.org/licenses/odbl/1-0/ (full text in licenses/OpenStreetMap-ODbL-1.0.txt on this stick), see https://www.openstreetmap.org/copyright, and from Natural Earth (public domain). The world tiles are a Produced Work from OpenStreetMap data.
- Land cover on the world map at zoom 0 to 7: ESA WorldCover 2020, © ESA WorldCover project 2020 / Contains modified Copernicus Sentinel data (2020) processed by ESA WorldCover consortium, https://esa-worldcover.org. Licensed under Creative Commons Attribution 4.0 (CC BY 4.0), https://creativecommons.org/licenses/by/4.0/. It reaches the Protomaps basemap through the Daylight landcover theme, which turns it into vector shapes.
- World place search: GeoNames, https://www.geonames.org, the cities500 list (populated places with 500 or more people). Licensed under Creative Commons Attribution 4.0 (CC BY 4.0), https://creativecommons.org/licenses/by/4.0/. Changed for Prep Stick: limited to current populated places, sorted into cities, towns, villages, and neighborhoods, with region and country names added. GeoNames provides the data \"as is\", without warranty or any representation of accuracy, timeliness, or completeness.

Map software for the world map: pmtiles (BSD-3-Clause), used to cut the world tiles from the Protomaps build.
{}",
        method_md(meta)
    )
}

/// ODbL 1.0 section 4.6: how the world overview's files were made, from the fields
/// its `region-world.json` has (a missing field is left out, never printed as
/// unknown).
fn method_md(meta: &Value) -> String {
    let built = meta["built"]
        .as_str()
        .map(|b| format!("Built {b} with"))
        .unwrap_or_else(|| "Built with".into());
    let mut md = format!(
        "
### How these files were made

The ODbL 1.0 (section 4.6) asks for the method, so here it is. {built} map-build, Prep Stick's map build tool: `map-build world`.

"
    );
    let p = &meta["sources"]["protomaps"];
    if p.is_object() {
        let zoom = meta["max_zoom"]
            .as_u64()
            .or_else(|| p["max_zoom"].as_u64())
            .map(|z| format!(" with `--maxzoom={z}`,"))
            .unwrap_or_default();
        md.push_str(&format!(
            "- World map tiles (`basemap-world.pmtiles`): cut with `pmtiles extract` (go-pmtiles, https://github.com/protomaps/go-pmtiles) from {},{zoom} the whole planet. The tiles are copied as they are; only the zoom levels are cut.{}\n",
            planet_build_md(p),
            planet_tail_md(p)
        ));
    }
    let g = &meta["sources"]["geonames"];
    if g.is_object() {
        md.push_str(&format!(
            "- World place search (`gazetteer-world.sqlite`): {}: current populated places only{}.\n",
            geonames_file_md(g),
            places_md(g)
        ));
    }
    md
}

/// `1234567` as `1,234,567`.
pub(crate) fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The planet build a cut came from (a `sources.protomaps` entry): "the Protomaps
/// daily planet build 20261201, <url> (<bytes> bytes, BLAKE3 <hash>)", with the
/// fields it has.
pub(crate) fn planet_build_md(p: &Value) -> String {
    let mut s = String::from("the Protomaps daily planet build");
    if let Some(b) = p["build"].as_str() {
        s.push_str(&format!(" {b}"));
    }
    if let Some(u) = p["url"].as_str() {
        s.push_str(&format!(", {u}"));
    }
    let mut facts = Vec::new();
    if let Some(n) = p["planet_bytes"].as_u64() {
        facts.push(format!("{} bytes", grouped(n)));
    }
    if let Some(h) = p["planet_b3sum"].as_str() {
        facts.push(format!("BLAKE3 {h}"));
    }
    if !facts.is_empty() {
        s.push_str(&format!(" ({})", facts.join(", ")));
    }
    s
}

/// After a tiles bullet: how Protomaps makes the planet build, and the cut's own size
/// and hash when recorded.
pub(crate) fn planet_tail_md(p: &Value) -> String {
    let schema = p["schema_version"]
        .as_str()
        .map(|v| format!(", basemap schema {v}"))
        .unwrap_or_default();
    let mut s = format!(
        " Protomaps makes the planet build from OpenStreetMap with Planetiler (https://github.com/protomaps/basemaps{schema})."
    );
    let mut result = Vec::new();
    if let Some(n) = p["extract_bytes"].as_u64() {
        result.push(format!("{} bytes", grouped(n)));
    }
    if let Some(h) = p["extract_sha256"].as_str() {
        result.push(format!("SHA-256 {h}"));
    }
    if !result.is_empty() {
        s.push_str(&format!(" Result: {}.", result.join(", ")));
    }
    s
}

/// A GeoNames download (a `sources.geonames` entry): "GeoNames <url>, downloaded
/// <date> (SHA-256 <hash>)", with the fields it has.
pub(crate) fn geonames_file_md(g: &Value) -> String {
    let mut s = String::from("GeoNames");
    if let Some(f) = g["file"].as_str() {
        s.push_str(&format!(" {f}"));
    }
    if let Some(d) = g["downloaded"].as_str() {
        s.push_str(&format!(", downloaded {d}"));
    }
    if let Some(h) = g["zip_sha256"].as_str() {
        s.push_str(&format!(" (SHA-256 {h})"));
    }
    s
}

/// "; 1,772,513 places" from an entry's `places`, or nothing.
pub(crate) fn places_md(v: &Value) -> String {
    v["places"]
        .as_u64()
        .map(|n| format!("; {} places", grouped(n)))
        .unwrap_or_default()
}

/// `countryInfo.txt`: ISO code to country name.
pub(crate) fn parse_countries(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() > 4 && !f[0].is_empty()).then(|| (f[0].to_string(), f[4].to_string()))
        })
        .collect()
}

/// `admin1CodesASCII.txt`: `US.NC` to `North Carolina`.
pub(crate) fn parse_admin1(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() > 1 && !f[0].is_empty()).then(|| (f[0].to_string(), f[1].to_string()))
        })
        .collect()
}

#[derive(Debug, PartialEq)]
struct City {
    name: String,
    kind: &'static str,
    lat: f64,
    lon: f64,
    importance: i64,
    area: String,
}

/// Gazetteer kind for a GeoNames populated place, or `None` to leave it out
/// (historical, destroyed, or abandoned places).
pub(crate) fn kind_for(code: &str, population: u64) -> Option<&'static str> {
    Some(match code {
        "PPLH" | "PPLQ" | "PPLW" | "PPLCH" => return None,
        "PPLX" => "suburb",
        "PPLC" => "city",
        _ if population >= 100_000 => "city",
        "PPLA" if population >= 20_000 => "city",
        _ if population >= 10_000 => "town",
        "PPLA" | "PPLA2" => "town",
        _ => "village",
    })
}

/// Bigger places sort first: the kind's importance plus 10 per power of ten people.
pub(crate) fn importance_for(kind: &str, population: u64) -> i64 {
    prepstick_maps::gazetteer::importance(kind) + ((population.max(1) as f64).log10() * 10.0) as i64
}

/// Latin letters only (through Latin Extended-B and Latin Extended Additional),
/// so the label glyphs on the stick can draw it.
pub(crate) fn is_latin(s: &str) -> bool {
    s.chars().all(|c| {
        let u = c as u32;
        u < 0x250 || (0x1E00..0x1F00).contains(&u) || (0x2000..0x2070).contains(&u)
    })
}

/// One `cities500.txt` line (the GeoNames main table, 19 tab-separated fields).
fn parse_city(
    line: &str,
    countries: &HashMap<String, String>,
    admin1: &HashMap<String, String>,
) -> Option<City> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() < 15 || f[6] != "P" {
        return None;
    }
    let population: u64 = f[14].parse().unwrap_or(0);
    let kind = kind_for(f[7], population)?;
    let name = if is_latin(f[1]) { f[1] } else { f[2] }.trim();
    if name.is_empty() {
        return None;
    }
    let (lat, lon) = (f[4].parse::<f64>().ok()?, f[5].parse::<f64>().ok()?);
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    let mut area = Vec::new();
    if let Some(a) = admin1.get(&format!("{}.{}", f[8], f[10]))
        && !a.eq_ignore_ascii_case(name)
        && is_latin(a)
    {
        area.push(a.as_str());
    }
    if let Some(c) = countries.get(f[8]) {
        area.push(c.as_str());
    }
    Some(City {
        name: name.to_string(),
        kind,
        lat,
        lon,
        importance: importance_for(kind, population),
        area: area.join(", "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARIS: &str = "2988507\tParis\tParis\tLutetia,Paris\t48.85341\t2.3488\tP\tPPLC\tFR\t\t11\t75\t751\t75056\t2138551\t\t42\tEurope/Paris\t2024-09-05";
    const PARIS_TX: &str = "4717560\tParis\tParis\t\t33.66094\t-95.55551\tP\tPPLA2\tUS\t\tTX\t277\t\t\t24782\t180\t182\tAmerica/Chicago\t2017-03-09";
    const MOSCOW: &str = "524901\tМосква\tMoskva\t\t55.75222\t37.61556\tP\tPPLC\tRU\t\t48\t\t\t\t13010112\t\t144\tEurope/Moscow\t2024-01-01";
    const RUIN: &str = "1\tOld Town\tOld Town\t\t10\t10\tP\tPPLQ\tUS\t\tTX\t\t\t\t900\t\t\t\t";

    fn tables() -> (HashMap<String, String>, HashMap<String, String>) {
        let countries = parse_countries(
            "#ISO\tISO3\tISO-Numeric\tfips\tCountry\n\
             FR\tFRA\t250\tFR\tFrance\n\
             US\tUSA\t840\tUS\tUnited States\n\
             RU\tRUS\t643\tRS\tRussia\n",
        );
        let admin1 = parse_admin1(
            "FR.11\tÎle-de-France\tIle-de-France\t3012874\n\
             US.TX\tTexas\tTexas\t4736286\n\
             RU.48\tMoscow\tMoscow\t524894\n",
        );
        (countries, admin1)
    }

    #[test]
    fn parses_geonames_lines() {
        let (c, a) = tables();
        let p = parse_city(PARIS, &c, &a).unwrap();
        assert_eq!(p.name, "Paris");
        assert_eq!(p.kind, "city");
        assert_eq!(p.area, "Île-de-France, France");
        assert!((p.lat - 48.85341).abs() < 1e-9);
        let tx = parse_city(PARIS_TX, &c, &a).unwrap();
        assert_eq!(
            (tx.kind, tx.area.as_str()),
            ("town", "Texas, United States")
        );
        assert!(p.importance > tx.importance);
        // Non-Latin names fall back to the ASCII name; the region repeats the name.
        let m = parse_city(MOSCOW, &c, &a).unwrap();
        assert_eq!(
            (m.name.as_str(), m.area.as_str()),
            ("Moskva", "Moscow, Russia")
        );
        assert!(parse_city(RUIN, &c, &a).is_none());
        assert!(parse_city("short\tline", &c, &a).is_none());
    }

    #[test]
    fn extract_hash_is_checked_against_the_pin() {
        let cut = Path::new("basemap-world.pmtiles");
        let pin = pinned_extract_sha(PROTOMAPS_BUILD, DEFAULT_MAX_ZOOM);
        assert_eq!(pin, Some(PROTOMAPS_EXTRACT_SHA256));
        assert!(check_extract(PROTOMAPS_EXTRACT_SHA256, pin, cut).is_ok());
        let err = check_extract("00ff", pin, cut).unwrap_err().to_string();
        assert!(err.contains("not the pinned"), "{err}");
        // Another build or zoom has no pin: recorded, not checked.
        assert_eq!(pinned_extract_sha("20261201", DEFAULT_MAX_ZOOM), None);
        assert_eq!(pinned_extract_sha(PROTOMAPS_BUILD, 6), None);
        assert!(check_extract("00ff", None, cut).is_ok());
    }

    #[test]
    fn region_file_comes_before_the_world_files() {
        let tmp = tempfile::tempdir().unwrap();
        let w = World {
            cli: WorldCli::parse_from([
                "map-build world",
                "--out",
                tmp.path().join("maps").to_str().unwrap(),
                "--work",
                tmp.path().join("work").to_str().unwrap(),
            ]),
            dir: tmp.path().join("work"),
            downloads: tmp.path().join("dl"),
        };
        std::fs::create_dir_all(&w.cli.out).unwrap();
        std::fs::create_dir_all(&w.dir).unwrap();
        let sizes = w.write_region().unwrap();
        assert!(sizes.is_empty());
        let v: Value =
            serde_json::from_slice(&std::fs::read(w.out("region", "json")).unwrap()).unwrap();
        assert_eq!(v["schema"], prepstick_maps::SCHEMA_PROTOMAPS);
        assert_eq!(v["overview"], true);
        assert!(!w.out("region", "part").exists());
    }

    #[test]
    fn kinds_by_code_and_population() {
        assert_eq!(kind_for("PPL", 250_000), Some("city"));
        assert_eq!(kind_for("PPLA", 30_000), Some("city"));
        assert_eq!(kind_for("PPL", 30_000), Some("town"));
        assert_eq!(kind_for("PPLA2", 2_000), Some("town"));
        assert_eq!(kind_for("PPL", 600), Some("village"));
        assert_eq!(kind_for("PPLX", 50_000), Some("suburb"));
        assert_eq!(kind_for("PPLH", 50_000), None);
        assert!(is_latin("Zürich") && is_latin("Hà Nội") && !is_latin("東京"));
    }

    #[test]
    fn attribution_names_the_build_and_licenses() {
        let md = attribution_section(&json!({
            "max_zoom": 8,
            "sources": { "protomaps": { "build": "20261115", "schema_version": "4.15.2" } }
        }));
        assert!(md.contains("daily build 20261115, basemap schema 4.15.2"));
        assert!(md.contains("CC BY 4.0"));
        assert!(md.contains("ODbL"));
        assert!(md.contains("ESA WorldCover 2020"));
        assert!(!md.contains('\u{2014}') && !md.contains('\u{2013}'));
        // ODbL 4.6 method: only the fields the file has, never "unknown".
        assert!(md.contains("### How these files were made"));
        assert!(md.contains(
            "from the Protomaps daily planet build 20261115, with `--maxzoom=8`, the whole planet."
        ));
        assert!(!md.contains("unknown") && !md.contains("()") && !md.contains("Result:"));
        assert!(!md.contains("World place search (`gazetteer-world.sqlite`)"));

        let md = attribution_section(&json!({
            "built": "2026-11-15",
            "max_zoom": 8,
            "sources": {
                "protomaps": {
                    "build": "20261115",
                    "url": "https://build.protomaps.com/20261115.pmtiles",
                    "schema_version": "4.15.2",
                    "planet_bytes": 139_000_000_123u64,
                    "planet_b3sum": "b3",
                    "extract_bytes": 561_362_308,
                    "extract_sha256": "2f60"
                },
                "geonames": {
                    "file": "https://download.geonames.org/export/dump/cities500.zip",
                    "downloaded": "2026-11-15",
                    "zip_sha256": "c5",
                    "places": 230_123
                }
            }
        }));
        assert!(md.contains(
            "Built 2026-11-15 with map-build, Prep Stick's map build tool: `map-build world`."
        ));
        assert!(md.contains("planet build 20261115, https://build.protomaps.com/20261115.pmtiles (139,000,000,123 bytes, BLAKE3 b3), with `--maxzoom=8`, the whole planet."));
        assert!(md.contains("(https://github.com/protomaps/basemaps, basemap schema 4.15.2). Result: 561,362,308 bytes, SHA-256 2f60.\n"));
        assert!(md.contains("- World place search (`gazetteer-world.sqlite`): GeoNames https://download.geonames.org/export/dump/cities500.zip, downloaded 2026-11-15 (SHA-256 c5): current populated places only; 230,123 places.\n"));
        assert!(!md.contains('\u{2014}') && !md.contains('\u{2013}'));
    }

    #[test]
    fn numbers_are_grouped_by_thousands() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(8_996_928_600), "8,996,928,600");
        assert_eq!(grouped(u64::MAX), "18,446,744,073,709,551,615");
    }
}
