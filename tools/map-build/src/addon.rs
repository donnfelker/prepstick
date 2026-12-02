//! `map-build extract-region <id>`: a map region add-on (`map-<id>`).
//!
//! - `basemap`: `pmtiles extract` of the region's boxes from the same pinned
//!   Protomaps build as the world overview, to the catalog's zoom (z15), or to the
//!   region's own `max_zoom` when the catalog gives one (North America stops at
//!   z13 to fit a 64 GB stick) (`basemap-<id>.pmtiles`, Protomaps basemap schema).
//! - `gazetteer`: GeoNames `allCountries` cut to the boxes, with the feature classes
//!   a person looks for on a map: towns, hospitals and clinics, fire and police
//!   stations, schools, airports, huts, peaks and passes, lakes, springs, wells,
//!   streams, waterfalls, islands, beaches, parks (`gazetteer-<id>.sqlite`).
//!   Features GNIS marks "(historical)" are left out. With an OSM extract
//!   (`--pbf`, or `--roads`), hospitals, clinics, pharmacies, fuel, police and fire
//!   stations, shelters, and drinking water come from OSM instead, as in the topo
//!   packs; without one, `region-<id>.json` says `"safety_pois": false`.
//! - `roads` (with `--roads`, US states, or `--pbf`): the road graph from the
//!   extract, so directions work there (`roads-<id>.bin`).
//! - `manifest`: `region-<id>.json` with `"schema": "protomaps"`, the boxes, the
//!   sources, and the credits section, and `ATTRIBUTION.md` for the output folder.
//!
//! Regions come from the catalog, `tools/map-build/regions.json`: the 15 world
//! regions and the 50 US states, with boxes and expected sizes. `--list` prints it
//! and `--measure` rewrites its sizes from `pmtiles extract --dry-run`.
//!
//! The output folder is a set of files for the add-on component `map-<id>` (packed
//! by `make-update`); the app reads them from `maps/` like any region.

use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, bail};
use clap::{Parser, ValueEnum};
use prepstick_maps::GazetteerWriter;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::world::{self, GEONAMES_BASE, PROTOMAPS_BASE};
use crate::{fetch, file_size, roads, run};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
enum Step {
    /// Cut the region's boxes from the Protomaps build (pmtiles extract).
    Basemap,
    /// GeoNames allCountries cut to the boxes, as an FTS5 gazetteer.
    Gazetteer,
    /// Road graph from the OSM extract (needs --roads or --pbf).
    Roads,
    /// region-<id>.json and ATTRIBUTION.md.
    Manifest,
}

#[derive(Parser, Debug)]
#[command(
    name = "map-build extract-region",
    about = "Build a map region add-on: Protomaps tiles to z15, GeoNames place names, and for US states a road graph"
)]
struct AddonCli {
    /// Region id from the catalog, for example `us-nc` or `new-zealand`.
    id: Option<String>,
    /// List the catalog and exit.
    #[arg(long)]
    list: bool,
    /// Measure every region (or those in --only) with pmtiles extract --dry-run
    /// and rewrite the catalog's expected sizes, each at the region's zoom.
    #[arg(long)]
    measure: bool,
    /// With --measure: only these region ids, comma separated.
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    /// The region catalog.
    #[arg(long, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/regions.json"))]
    catalog: PathBuf,
    /// Protomaps daily build to cut from, as YYYYMMDD. Default: the catalog's.
    #[arg(long)]
    build: Option<String>,
    /// Highest zoom kept. Default: the region's in the catalog (15 unless the
    /// region gives its own). With --measure, the measured regions are recorded at
    /// this zoom.
    #[arg(long)]
    max_zoom: Option<u8>,
    /// Build the road graph (and take safety places) from the region's Geofabrik
    /// extract.
    #[arg(long)]
    roads: bool,
    /// A local .osm.pbf for the road graph and safety places, instead of the
    /// catalog's Geofabrik URL. Adds the roads step to the default steps.
    #[arg(long)]
    pbf: Option<PathBuf>,
    /// Output maps folder (the add-on's files).
    #[arg(long, default_value = "tools/map-build/out/addons/maps")]
    out: PathBuf,
    /// Downloads and intermediates (gitignored).
    #[arg(long, default_value = "tools/map-build/out")]
    work: PathBuf,
    /// Steps to run, comma separated. Default: basemap, gazetteer, manifest (and
    /// roads with --roads or --pbf).
    #[arg(long, value_delimiter = ',')]
    steps: Vec<Step>,
    /// Replace files already in the output folder.
    #[arg(long)]
    force: bool,
}

/// `tools/map-build/regions.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    pub about: String,
    pub protomaps_build: String,
    pub max_zoom: u8,
    /// Date the sizes were measured.
    pub measured: Option<String>,
    pub regions: Vec<CatalogRegion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogRegion {
    pub id: String,
    pub name: String,
    /// `world` or `us-state`.
    pub group: String,
    /// `[west, south, east, north]` each; none crosses 180°.
    pub boxes: Vec<[f64; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Geofabrik extract for the road graph and safety places (US states, New
    /// Zealand).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geofabrik: Option<String>,
    /// Highest zoom for this region, when it is not the catalog's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_zoom: Option<u8>,
    /// Basemap extract size at the region's max zoom (pmtiles extract --dry-run).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_bytes: Option<u64>,
    /// Size of the Geofabrik extract (a road graph is about half of it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pbf_bytes: Option<u64>,
}

impl Catalog {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let c: Self = serde_json::from_slice(
            &std::fs::read(path).with_context(|| format!("read {}", path.display()))?,
        )
        .with_context(|| format!("parse {}", path.display()))?;
        c.check()?;
        Ok(c)
    }

    /// Ids are file-name safe and unique; boxes are real boxes.
    pub fn check(&self) -> anyhow::Result<()> {
        let mut seen = std::collections::HashSet::new();
        for r in &self.regions {
            if !valid_id(&r.id) {
                bail!("region id {:?}: lowercase letters, digits, hyphens", r.id);
            }
            if r.id == world::REGION {
                bail!("region id {:?} is the world overview's", r.id);
            }
            if !seen.insert(&r.id) {
                bail!("region id {:?} is listed twice", r.id);
            }
            if r.boxes.is_empty() {
                bail!("region {:?} has no boxes", r.id);
            }
            if let Some(z) = r.max_zoom
                && !(1..=15).contains(&z)
            {
                bail!("region {:?}: max_zoom {z} is not 1 to 15", r.id);
            }
            for b in &r.boxes {
                if !(b[0] < b[2]
                    && b[1] < b[3]
                    && (-180.0..=180.0).contains(&b[0])
                    && (-180.0..=180.0).contains(&b[2])
                    && (-85.06..=85.06).contains(&b[1])
                    && (-85.06..=85.06).contains(&b[3]))
                {
                    bail!("region {:?}: box {b:?} is not west,south,east,north", r.id);
                }
            }
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&CatalogRegion> {
        self.regions.iter().find(|r| r.id == id)
    }

    /// The highest zoom a region is cut to: its own, else the catalog's.
    pub fn zoom_for(&self, r: &CatalogRegion) -> u8 {
        r.max_zoom.unwrap_or(self.max_zoom)
    }

    /// The catalog file: the header fields, then one region per line.
    pub fn to_text(&self) -> anyhow::Result<String> {
        let mut out = String::from("{\n");
        for (k, v) in [
            ("about", serde_json::to_string(&self.about)?),
            (
                "protomaps_build",
                serde_json::to_string(&self.protomaps_build)?,
            ),
            ("max_zoom", self.max_zoom.to_string()),
            ("measured", serde_json::to_string(&self.measured)?),
        ] {
            out.push_str(&format!("  \"{k}\": {v},\n"));
        }
        out.push_str("  \"regions\": [\n");
        for (i, r) in self.regions.iter().enumerate() {
            let sep = if i + 1 < self.regions.len() { "," } else { "" };
            out.push_str(&format!("    {}{sep}\n", serde_json::to_string(r)?));
        }
        out.push_str("  ]\n}\n");
        Ok(out)
    }
}

impl CatalogRegion {
    /// Union of the boxes.
    pub fn bbox(&self) -> [f64; 4] {
        self.boxes
            .iter()
            .copied()
            .reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            })
            .unwrap_or([0.0; 4])
    }

    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        self.boxes
            .iter()
            .any(|b| lon >= b[0] && lon <= b[2] && lat >= b[1] && lat <= b[3])
    }

    /// The boxes as a GeoJSON MultiPolygon, for `pmtiles extract --region`.
    pub fn geojson(&self) -> Value {
        let polys: Vec<Value> = self
            .boxes
            .iter()
            .map(|b| {
                json!([[
                    [b[0], b[1]],
                    [b[2], b[1]],
                    [b[2], b[3]],
                    [b[0], b[3]],
                    [b[0], b[1]]
                ]])
            })
            .collect();
        json!({ "type": "MultiPolygon", "coordinates": polys })
    }

    /// A short hash of the boxes, so a cached extract is reused only for the
    /// same area.
    pub fn boxes_tag(&self) -> String {
        let mut h = Sha256::new();
        h.update(serde_json::to_vec(&self.boxes).unwrap_or_default());
        h.finalize()[..4]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 60
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

struct Addon {
    cli: AddonCli,
    region: CatalogRegion,
    build: String,
    max_zoom: u8,
    dir: PathBuf,
}

/// Run `map-build extract-region ...`; `args` starts with the program name.
pub fn main(args: impl IntoIterator<Item = String>) -> anyhow::Result<()> {
    let cli = AddonCli::parse_from(args);
    let catalog = Catalog::load(&cli.catalog)?;
    if cli.list {
        for r in &catalog.regions {
            println!(
                "{:<24} {:<28} z{:<3} {:>10}{}",
                r.id,
                r.name,
                catalog.zoom_for(r),
                r.expected_bytes.map(human).unwrap_or_else(|| "?".into()),
                if r.geofabrik.is_some() {
                    "  roads available"
                } else {
                    ""
                }
            );
        }
        return Ok(());
    }
    if cli.measure {
        return measure(&cli, catalog);
    }
    let id = cli
        .id
        .clone()
        .context("name a region id (map-build extract-region --list shows them)")?;
    let region = catalog
        .get(&id)
        .with_context(|| format!("{id:?} is not in {}", cli.catalog.display()))?
        .clone();
    let build = cli
        .build
        .clone()
        .unwrap_or_else(|| catalog.protomaps_build.clone());
    if build.len() != 8 || !build.chars().all(|c| c.is_ascii_digit()) {
        bail!("--build is a Protomaps daily build date, YYYYMMDD");
    }
    let max_zoom = cli.max_zoom.unwrap_or(catalog.zoom_for(&region));
    if !(1..=15).contains(&max_zoom) {
        bail!("--max-zoom is 1 to 15");
    }
    let dir = cli.work.join("regions").join(&id);
    std::fs::create_dir_all(&dir)?;
    std::fs::create_dir_all(&cli.out)?;
    let steps = steps_to_run(&cli.steps, cli.roads || cli.pbf.is_some());
    let a = Addon {
        cli,
        region,
        build,
        max_zoom,
        dir,
    };
    for step in steps {
        eprintln!("== {id} {step:?}");
        let started = std::time::Instant::now();
        match step {
            Step::Basemap => a.basemap(),
            Step::Gazetteer => a.gazetteer(),
            Step::Roads => a.roads(),
            Step::Manifest => a.manifest(),
        }
        .with_context(|| format!("step {step:?}"))?;
        eprintln!("   {step:?} took {:.1}s", started.elapsed().as_secs_f64());
    }
    Ok(())
}

/// `1.2 GB`, `634 MB`.
fn human(bytes: u64) -> String {
    if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{} MB", (bytes as f64 / 1e6).round() as u64)
    }
}

/// The archive size from `pmtiles extract --dry-run` output: "... for an archive
/// size of 634 MB".
fn parse_dry_run(text: &str) -> Option<u64> {
    let rest = text.rsplit("archive size of ").next()?;
    let mut it = rest.split_whitespace();
    let n: f64 = it.next()?.parse().ok()?;
    let unit = match it.next()? {
        "B" => 1.0,
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((n * unit).round() as u64)
}

/// Content-Length from `curl -sI`.
fn remote_size(url: &str) -> Option<u64> {
    let o = Command::new("curl")
        .args(["-fsSIL", "--max-time", "60", url])
        .output()
        .ok()?;
    if !o.status.success() {
        return None;
    }
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())?
        })
        .next_back()
}

fn extract_cmd(
    region: &CatalogRegion,
    url: &str,
    out: &Path,
    dir: &Path,
    max_zoom: u8,
) -> anyhow::Result<Command> {
    let mut cmd = Command::new("pmtiles");
    cmd.arg("extract").arg(url).arg(out);
    if region.boxes.len() == 1 {
        let b = region.boxes[0];
        cmd.arg(format!("--bbox={},{},{},{}", b[0], b[1], b[2], b[3]));
    } else {
        let gj = dir.join(format!("region-{}.geojson", region.boxes_tag()));
        std::fs::write(&gj, serde_json::to_vec(&region.geojson())?)?;
        cmd.arg(format!("--region={}", gj.display()));
    }
    cmd.arg(format!("--maxzoom={max_zoom}"));
    Ok(cmd)
}

/// `osmium extract` of an OSM extract to the region's boxes. A state's or
/// country's extract can hold far islands (New Zealand's runs from -178 to 178
/// degrees of longitude, with the Chatham Islands), so the road graph and the
/// safety places are built from the boxes only, like the topo packs.
fn clip_cmd(region: &CatalogRegion, pbf: &Path, out: &Path, dir: &Path) -> anyhow::Result<Command> {
    let mut cmd = Command::new("osmium");
    cmd.args(["extract", "--overwrite"]);
    if region.boxes.len() == 1 {
        let b = region.boxes[0];
        cmd.arg("-b")
            .arg(format!("{},{},{},{}", b[0], b[1], b[2], b[3]));
    } else {
        let gj = dir.join(format!("region-{}.geojson", region.boxes_tag()));
        std::fs::write(&gj, serde_json::to_vec(&region.geojson())?)?;
        cmd.arg("-p").arg(gj);
    }
    cmd.arg(pbf).arg("-o").arg(out);
    Ok(cmd)
}

fn measure(cli: &AddonCli, mut catalog: Catalog) -> anyhow::Result<()> {
    let build = cli
        .build
        .clone()
        .unwrap_or_else(|| catalog.protomaps_build.clone());
    if cli.max_zoom.is_some_and(|z| !(1..=15).contains(&z)) {
        bail!("--max-zoom is 1 to 15");
    }
    let url = format!("{PROTOMAPS_BASE}/{build}.pmtiles");
    let dir = cli.work.join("regions");
    std::fs::create_dir_all(&dir)?;
    let default_zoom = catalog.max_zoom;
    for r in catalog.regions.iter_mut() {
        if !cli.only.is_empty() && !cli.only.contains(&r.id) {
            continue;
        }
        let max_zoom = measure_zoom(r, default_zoom, cli.max_zoom);
        let out = dir.join("dry-run.pmtiles");
        let o = extract_cmd(r, &url, &out, &dir, max_zoom)?
            .arg("--dry-run")
            .output()
            .context("could not start pmtiles (is it installed?)")?;
        let text =
            String::from_utf8_lossy(&o.stderr).to_string() + &String::from_utf8_lossy(&o.stdout);
        match (o.status.success(), parse_dry_run(&text)) {
            (true, Some(bytes)) => r.expected_bytes = Some(bytes),
            _ => bail!(
                "pmtiles extract --dry-run for {} failed: {}",
                r.id,
                text.trim()
            ),
        }
        if let Some(g) = &r.geofabrik {
            r.pbf_bytes = remote_size(g).or(r.pbf_bytes);
        }
        eprintln!(
            "{:<24} z{:<3} {:>10}{}",
            r.id,
            max_zoom,
            human(r.expected_bytes.unwrap_or(0)),
            r.pbf_bytes
                .map(|b| format!("  (Geofabrik extract {})", human(b)))
                .unwrap_or_default()
        );
    }
    catalog.protomaps_build = build;
    catalog.measured = Some(chrono::Utc::now().format("%Y-%m-%d").to_string());
    world::write_atomic(&cli.catalog, catalog.to_text()?.as_bytes())
}

/// Read every directory of a cut (no tile data) and check it against its header,
/// so a cut that stopped early or was damaged fails here instead of on a stick.
fn check_cut(path: &Path, max_zoom: u8) -> anyhow::Result<prepstick_maps::pmtiles::ArchiveCheck> {
    let c = prepstick_maps::pmtiles::check_archive(path)
        .with_context(|| format!("{} is not a whole PMTiles archive", path.display()))?;
    if c.header.max_zoom != max_zoom {
        bail!(
            "{} has tiles to zoom {}, not {max_zoom}",
            path.display(),
            c.header.max_zoom
        );
    }
    eprintln!(
        "  checked: {} tiles in {} entries, {} leaf directories (the largest {} entries, {} bytes), {} directory bytes read",
        c.addressed_tiles,
        c.tile_entries,
        c.leaf_directories,
        c.largest_leaf_entries,
        c.largest_leaf_bytes,
        c.bytes_read
    );
    Ok(c)
}

/// The zoom a region is measured at, recorded on the region so its expected size
/// and its zoom always go together: `--max-zoom` when given (kept on the region
/// unless it is the catalog's), else the region's own zoom, else the catalog's.
fn measure_zoom(r: &mut CatalogRegion, default_zoom: u8, asked: Option<u8>) -> u8 {
    if let Some(z) = asked {
        r.max_zoom = (z != default_zoom).then_some(z);
    }
    r.max_zoom.unwrap_or(default_zoom)
}

/// The steps a run does, in order: the named ones, or by default basemap,
/// gazetteer, manifest, and roads when a road graph was asked for (`--roads` or
/// `--pbf`).
fn steps_to_run(named: &[Step], roads: bool) -> Vec<Step> {
    let mut s = if named.is_empty() {
        let mut s = vec![Step::Basemap, Step::Gazetteer, Step::Manifest];
        if roads {
            s.push(Step::Roads);
        }
        s
    } else {
        named.to_vec()
    };
    s.sort();
    s.dedup();
    s
}

/// Gazetteer kind for a GeoNames feature (class and code), or `None` to leave it
/// out. Historical and abandoned features (codes ending in `Q`, `PPLH`, `PPLW`)
/// are not listed.
pub fn kind_for(class: &str, code: &str, population: u64) -> Option<&'static str> {
    Some(match (class, code) {
        ("P", "PPL" | "PPLL" | "PPLF" | "PPLS" | "PPLR") if population == 0 => "hamlet",
        ("P", _) => return world::kind_for(code, population),
        ("S", "HSP" | "HSPD" | "CTRM") => "hospital",
        ("S", "HSPC") => "clinic",
        ("S", "FIRE") => "fire_station",
        ("S", "PP") => "police",
        ("S", "SCH" | "SCHC") => "school",
        ("S", "AIRP" | "AIRF") => "airport",
        ("S", "HUT" | "HUTS") => "hut",
        ("S", "CMP") => "camp",
        ("H", "LK" | "LKS" | "LKC" | "LKO" | "LKN" | "RSV" | "PND" | "PNDS" | "BAY") => "water",
        ("H", "SPNG") => "spring",
        ("H", "WLL" | "WLLS" | "WTRH") => "water_source",
        ("H", "STM" | "STMS") => "stream",
        ("H", "FLLS") => "waterfall",
        ("H", "GLCR") => "glacier",
        ("T", "MT" | "MTS" | "PK" | "PKS" | "HLL") => "peak",
        ("T", "PASS") => "pass",
        ("T", "ISL" | "ISLS" | "ISLET") => "island",
        ("T", "BCH" | "BCHS") => "beach",
        ("L", "PRK" | "RESN" | "RESF" | "RESW") => "park",
        _ => return None,
    })
}

#[derive(Debug, PartialEq)]
struct Feature {
    name: String,
    kind: &'static str,
    lat: f64,
    lon: f64,
    importance: i64,
    area: String,
}

/// Kinds the gazetteer takes from OpenStreetMap when the run has an OSM extract
/// (the same tags the topo packs use, `osm::classify`). GeoNames has few of them
/// (two hospitals in all of New Zealand), so its entries of these kinds are then
/// left out.
pub const SAFETY_KINDS: &[&str] = &[
    "hospital",
    "clinic",
    "pharmacy",
    "fuel",
    "police",
    "fire_station",
    "shelter",
    "drinking_water",
];

/// One `allCountries.txt` line, kept when it is inside the region, current (not
/// historical), and of a kind we list. With `safety_from_osm`, the
/// [`SAFETY_KINDS`] come from OpenStreetMap instead and are left out here.
fn parse_feature(
    line: &str,
    region: &CatalogRegion,
    countries: &std::collections::HashMap<String, String>,
    admin1: &std::collections::HashMap<String, String>,
    safety_from_osm: bool,
) -> Option<Feature> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() < 15 {
        return None;
    }
    let (lat, lon) = (f[4].parse::<f64>().ok()?, f[5].parse::<f64>().ok()?);
    if !region.contains(lat, lon) {
        return None;
    }
    // GNIS features that are gone keep a current code and say so in the name:
    // "Highland Hospital (historical)".
    if [f[1], f[2]]
        .iter()
        .any(|n| n.to_ascii_lowercase().contains("(historical)"))
    {
        return None;
    }
    let population: u64 = f[14].parse().unwrap_or(0);
    let kind = kind_for(f[6], f[7], population)?;
    if safety_from_osm && SAFETY_KINDS.contains(&kind) {
        return None;
    }
    let name = if world::is_latin(f[1]) { f[1] } else { f[2] }.trim();
    if name.is_empty() {
        return None;
    }
    let mut area = Vec::new();
    if let Some(a) = admin1.get(&format!("{}.{}", f[8], f[10]))
        && !a.eq_ignore_ascii_case(name)
        && world::is_latin(a)
    {
        area.push(a.as_str());
    }
    if let Some(c) = countries.get(f[8]) {
        area.push(c.as_str());
    }
    let importance = if f[6] == "P" {
        world::importance_for(kind, population)
    } else {
        prepstick_maps::gazetteer::importance(kind)
    };
    Some(Feature {
        name: name.to_string(),
        kind,
        lat,
        lon,
        importance,
        area: area.join(", "),
    })
}

impl Addon {
    fn id(&self) -> &str {
        &self.region.id
    }
    fn out(&self, kind: &str, ext: &str) -> PathBuf {
        self.cli.out.join(format!("{kind}-{}.{ext}", self.id()))
    }
    fn work(&self, name: &str) -> PathBuf {
        self.dir.join(name)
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

    /// Source records, kept across separate step runs (`sources.json`). `None`
    /// removes the entry.
    fn set_records(&self, entries: &[(&str, Option<Value>)]) -> anyhow::Result<()> {
        let path = self.work("sources.json");
        let mut all = self.records();
        for (key, value) in entries {
            match value {
                Some(v) => {
                    eprintln!("  {key}: {v}");
                    all.insert(key.to_string(), v.clone());
                }
                None => {
                    all.remove(*key);
                }
            }
        }
        world::write_atomic(&path, &serde_json::to_vec_pretty(&all)?)
    }
    fn records(&self) -> BTreeMap<String, Value> {
        std::fs::read(self.work("sources.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Record a step's sources, write `region-<id>.json` with them, then install
    /// the step's file and rewrite the region file with its size. The region file
    /// (schema, credits) is complete before the file it describes appears.
    fn finish_step(
        &self,
        kind: &str,
        built: &Path,
        dest: &Path,
        entries: &[(&str, Option<Value>)],
    ) -> anyhow::Result<()> {
        self.set_records(entries)?;
        self.write_region(Some(kind))?;
        world::install(built, dest)?;
        self.write_region(None).map(|_| ())
    }

    /// The OSM extract for this run, clipped to the boxes (`clip_cmd`), and where
    /// it came from. `None` without `--pbf` or `--roads`.
    fn clipped_pbf(&self) -> anyhow::Result<Option<(PathBuf, String, PathBuf)>> {
        let Some((pbf, source)) = self.pbf()? else {
            return Ok(None);
        };
        let clipped = self.work(&format!("clipped-{}.osm.pbf", self.region.boxes_tag()));
        run(&mut clip_cmd(&self.region, &pbf, &clipped, &self.dir)?)?;
        Ok(Some((clipped, source, pbf)))
    }

    /// The OSM extract for this run: `--pbf`, or the catalog's Geofabrik extract
    /// (downloaded when missing) with `--roads`. `None` without either.
    fn pbf(&self) -> anyhow::Result<Option<(PathBuf, String)>> {
        if let Some(p) = &self.cli.pbf {
            if !p.is_file() {
                bail!("{} is not a file", p.display());
            }
            // The file name only: the credits do not carry a local path.
            let name = p.file_name().map(|n| n.to_string_lossy().to_string());
            return Ok(Some((
                p.clone(),
                name.unwrap_or_else(|| "a local file".into()),
            )));
        }
        if !self.cli.roads {
            return Ok(None);
        }
        let Some(url) = &self.region.geofabrik else {
            bail!(
                "{} has no Geofabrik extract in the catalog; pass --pbf for a road graph",
                self.id()
            );
        };
        let name = url.rsplit('/').next().unwrap_or("extract.osm.pbf");
        let p = self.cli.work.join("downloads").join(name);
        fetch(url, &p)?;
        Ok(Some((p, url.clone())))
    }

    fn basemap(&self) -> anyhow::Result<()> {
        let dest = self.out("basemap", "pmtiles");
        self.refuse_overwrite(&dest)?;
        let listing = world::build_listing(&self.cli.work.join("regions"), &self.build)?;
        let url = format!("{PROTOMAPS_BASE}/{}.pmtiles", self.build);
        let cut = self.work(&format!(
            "basemap-{}-{}-z{}-{}.pmtiles",
            self.id(),
            self.build,
            self.max_zoom,
            self.region.boxes_tag()
        ));
        let check = if !cut.is_file() {
            let part = cut.with_extension("part");
            run(
                extract_cmd(&self.region, &url, &part, &self.dir, self.max_zoom)?
                    .arg("--download-threads=4"),
            )?;
            let check = check_cut(&part, self.max_zoom)?;
            std::fs::rename(&part, &cut)?;
            check
        } else {
            eprintln!("  using the cached extract {}", cut.display());
            check_cut(&cut, self.max_zoom)?
        };
        let entry = json!({
            "build": self.build,
            "url": url,
            "schema_version": listing["version"],
            "planet_bytes": listing["size"],
            "planet_b3sum": listing["b3sum"],
            "max_zoom": self.max_zoom,
            "boxes": self.region.boxes,
            "extract_bytes": file_size(&cut),
            "extract_sha256": world::sha256_file(&cut)?,
            "tiles": check.addressed_tiles,
        });
        self.finish_step("basemap", &cut, &dest, &[("protomaps", Some(entry))])
    }

    /// Safety places from the OSM extract, through GDAL's OSM driver like the topo
    /// packs. Returns the places inside the region, with their kinds.
    fn osm_pois(&self, pbf: &Path) -> anyhow::Result<Vec<crate::osm::Feature>> {
        let conf = Path::new(env!("CARGO_MANIFEST_DIR")).join("profile/osmconf.ini");
        let filter = "amenity IS NOT NULL OR healthcare IS NOT NULL OR emergency IS NOT NULL OR social_facility IS NOT NULL OR man_made IS NOT NULL OR \"natural\" = 'spring'";
        let mut out = Vec::new();
        for (layer, polygon) in [("points", false), ("multipolygons", true)] {
            let file = self.work(&format!("osm-pois-{layer}.geojsons"));
            let _ = std::fs::remove_file(&file);
            run(Command::new("ogr2ogr")
                .args(["-f", "GeoJSONSeq", "-oo"])
                .arg(format!("CONFIG_FILE={}", conf.display()))
                .arg("-where")
                .arg(filter)
                .arg(&file)
                .arg(pbf)
                .arg(layer))?;
            crate::osm::read_seq(&file, polygon, |f| {
                if SAFETY_KINDS.contains(&f.kind) && self.region.contains(f.lat, f.lon) {
                    out.push(f);
                }
            })?;
        }
        Ok(out)
    }

    fn gazetteer(&self) -> anyhow::Result<()> {
        let dest = self.out("gazetteer", "sqlite");
        self.refuse_overwrite(&dest)?;
        let downloads = self.cli.work.join("downloads").join("geonames");
        std::fs::create_dir_all(&downloads)?;
        let zip = downloads.join("allCountries.zip");
        let admin1 = downloads.join("admin1CodesASCII.txt");
        let countries = downloads.join("countryInfo.txt");
        for (name, path) in [
            ("allCountries.zip", &zip),
            ("admin1CodesASCII.txt", &admin1),
            ("countryInfo.txt", &countries),
        ] {
            fetch(&format!("{GEONAMES_BASE}/{name}"), path)?;
        }
        let countries = world::parse_countries(&std::fs::read_to_string(&countries)?);
        let admin1 = world::parse_admin1(&std::fs::read_to_string(&admin1)?);

        let pbf = self.clipped_pbf()?;
        let pois = match &pbf {
            Some((clipped, _, _)) => self.osm_pois(clipped)?,
            None => Vec::new(),
        };
        let safety_from_osm = !pois.is_empty();

        let built = self.work(&format!("gazetteer-{}.sqlite", self.id()));
        let g = GazetteerWriter::create(&built)?;
        let mut osm_kinds: BTreeMap<&str, u64> = BTreeMap::new();
        for f in &pois {
            g.add_place(
                &f.name,
                f.kind,
                f.lat,
                f.lon,
                prepstick_maps::gazetteer::importance(f.kind),
                Some(&self.region.name),
            )?;
            *osm_kinds.entry(f.kind).or_default() += 1;
        }
        // allCountries.txt is about 1.6 GB: read it as a stream from unzip.
        let mut child = Command::new("unzip")
            .arg("-p")
            .arg(&zip)
            .arg("allCountries.txt")
            .stdout(Stdio::piped())
            .spawn()
            .context("could not start unzip (is it installed?)")?;
        let stdout = child.stdout.take().context("unzip has no output")?;
        let mut kinds: BTreeMap<&str, u64> = BTreeMap::new();
        let mut read = 0u64;
        for line in std::io::BufReader::with_capacity(1 << 20, stdout).lines() {
            let line = line.context("allCountries.txt is not UTF-8")?;
            read += 1;
            if let Some(f) =
                parse_feature(&line, &self.region, &countries, &admin1, safety_from_osm)
            {
                g.add_place(&f.name, f.kind, f.lat, f.lon, f.importance, Some(&f.area))?;
                *kinds.entry(f.kind).or_default() += 1;
            }
        }
        let status = child.wait()?;
        if !status.success() {
            bail!("unzip {} failed with {status}", zip.display());
        }
        g.set_meta("region", self.id())?;
        g.set_meta("name", &self.region.name)?;
        g.set_meta("built", &chrono::Utc::now().format("%Y-%m-%d").to_string())?;
        g.set_meta(
            "source",
            if safety_from_osm {
                "GeoNames allCountries (CC BY 4.0), OpenStreetMap safety places (ODbL)"
            } else {
                "GeoNames allCountries (CC BY 4.0)"
            },
        )?;
        g.finish()?;
        let downloaded = zip.metadata().and_then(|m| m.modified()).ok().map(|t| {
            chrono::DateTime::<chrono::Utc>::from(t)
                .format("%Y-%m-%d")
                .to_string()
        });
        let geonames = json!({
            "file": format!("{GEONAMES_BASE}/allCountries.zip"),
            "downloaded": downloaded,
            "zip_sha256": world::sha256_file(&zip)?,
            "lines_read": read,
            "places": kinds.values().sum::<u64>(),
            "kinds": kinds,
            "gazetteer_bytes": file_size(&built),
        });
        let osm = match (&pbf, safety_from_osm) {
            (Some((_, source, p)), true) => Some(json!({
                "source": source,
                "pbf_downloaded": modified_utc(p),
                "places": osm_kinds.values().sum::<u64>(),
                "kinds": osm_kinds,
            })),
            _ => None,
        };
        self.finish_step(
            "gazetteer",
            &built,
            &dest,
            &[("geonames", Some(geonames)), ("osm_pois", osm)],
        )
    }

    fn roads(&self) -> anyhow::Result<()> {
        let dest = self.out("roads", "bin");
        self.refuse_overwrite(&dest)?;
        let Some((clipped, source, pbf)) = self.clipped_pbf()? else {
            bail!("the roads step needs --roads (the catalog's Geofabrik extract) or --pbf");
        };
        let built = self.work(&format!("roads-{}.bin", self.id()));
        let stats = roads::build_file(&clipped, &self.dir, self.region.bbox(), &built)?;
        let entry = json!({
            "source": source,
            "pbf_bytes": file_size(&pbf),
            "pbf_downloaded": modified_utc(&pbf),
            "summary": roads::describe(&stats),
            "roads_bytes": file_size(&built),
        });
        self.finish_step("roads", &built, &dest, &[("roads", Some(entry))])
    }

    fn manifest(&self) -> anyhow::Result<()> {
        let sizes = self.write_region(None)?;
        crate::write_attribution(&self.cli.out)?;
        eprintln!(
            "component map-{}: {sizes:?}, total {}",
            self.id(),
            human(sizes.values().sum::<u64>())
        );
        Ok(())
    }

    /// `region-<id>.json`, written atomically. Each step writes it before it
    /// installs its file (`pending` is that file's kind), so the tiles are never in
    /// the folder without the file that says they are in the Protomaps schema and
    /// names their credits. Sources are listed only for files in the output folder
    /// (or `pending`), so an older run's records do not add credits for files this
    /// folder does not have. Returns the sizes listed.
    fn write_region(&self, pending: Option<&str>) -> anyhow::Result<BTreeMap<String, u64>> {
        let mut sizes = BTreeMap::new();
        let mut present: Vec<&str> = pending.into_iter().collect();
        for (kind, ext) in [
            ("basemap", "pmtiles"),
            ("gazetteer", "sqlite"),
            ("roads", "bin"),
        ] {
            let p = self.out(kind, ext);
            if p.is_file() {
                sizes.insert(kind.to_string(), file_size(&p));
                present.push(kind);
            }
        }
        let sources: BTreeMap<String, Value> = self
            .records()
            .into_iter()
            .filter(|(key, _)| source_file_kind(key).is_some_and(|k| present.contains(&k)))
            .collect();
        let meta = region_json(&self.region, &self.build, self.max_zoom, &sizes, &sources);
        world::write_atomic(
            &self.out("region", "json"),
            &serde_json::to_vec_pretty(&meta)?,
        )?;
        Ok(sizes)
    }
}

/// The output file kind a `sources.json` entry describes.
fn source_file_kind(key: &str) -> Option<&'static str> {
    match key {
        "protomaps" => Some("basemap"),
        "geonames" | "osm_pois" => Some("gazetteer"),
        "roads" => Some("roads"),
        _ => None,
    }
}

/// A file's modification date, as a UTC `YYYY-MM-DD`.
fn modified_utc(p: &Path) -> Option<String> {
    p.metadata().and_then(|m| m.modified()).ok().map(|t| {
        chrono::DateTime::<chrono::Utc>::from(t)
            .format("%Y-%m-%d")
            .to_string()
    })
}

/// The contents of `region-<id>.json` for an add-on.
fn region_json(
    region: &CatalogRegion,
    build: &str,
    max_zoom: u8,
    sizes: &BTreeMap<String, u64>,
    sources: &BTreeMap<String, Value>,
) -> Value {
    let build = sources
        .get("protomaps")
        .and_then(|p| p["build"].as_str())
        .unwrap_or(build)
        .to_string();
    let mut attribution = vec![
        "© OpenStreetMap contributors".to_string(),
        format!("Protomaps basemap, build {build}"),
        "GeoNames (CC BY 4.0)".to_string(),
    ];
    if sources.contains_key("protomaps") {
        attribution.push("Natural Earth (public domain)".into());
        attribution.push("ESA WorldCover 2020 (CC BY 4.0)".into());
    }
    let built = chrono::Utc::now().format("%Y-%m-%d").to_string();
    json!({
        "name": region.name,
        "built": built,
        "schema": prepstick_maps::SCHEMA_PROTOMAPS,
        "overview": false,
        "component": format!("map-{}", region.id),
        "bbox": region.bbox(),
        "boxes": region.boxes,
        "max_zoom": max_zoom,
        "safety_pois": sources.contains_key("osm_pois"),
        "attribution": attribution,
        "credits_md": credits_md(region, &built, max_zoom, sources),
        "size_bytes": sizes,
        "sources": sources,
    })
}

/// The add-on's section of `ATTRIBUTION.md`.
/// The add-on's section of `ATTRIBUTION.md` and the About page: the credits, then how
/// the files were made (ODbL 1.0 section 4.6).
pub fn credits_md(
    region: &CatalogRegion,
    built: &str,
    max_zoom: u8,
    sources: &BTreeMap<String, Value>,
) -> String {
    let name = &region.name;
    let mut md = format!("## Region add-on: {name}\n\n");
    if let Some(p) = sources.get("protomaps") {
        let build = p["build"].as_str().unwrap_or("unknown");
        let version = p["schema_version"]
            .as_str()
            .map(|v| format!(", basemap schema {v}"))
            .unwrap_or_default();
        md.push_str(&format!(
            "- Map tiles (roads, buildings, places, points of interest, land cover, and water to zoom level {max_zoom}): the Protomaps basemap, daily build {build}{version}, https://protomaps.com. Made from OpenStreetMap data, © OpenStreetMap contributors, available under the Open Database License (ODbL) 1.0, https://opendatacommons.org/licenses/odbl/1-0/ (full text in licenses/OpenStreetMap-ODbL-1.0.txt on this stick), see https://www.openstreetmap.org/copyright, and from Natural Earth (public domain). The tiles are a Produced Work from OpenStreetMap data. Land cover at zoom 0 to 7: ESA WorldCover 2020, © ESA WorldCover project 2020 / Contains modified Copernicus Sentinel data (2020) processed by ESA WorldCover consortium, CC BY 4.0.\n"
        ));
    }
    if sources.contains_key("geonames") {
        md.push_str("- Place search: GeoNames, https://www.geonames.org, the allCountries list cut to this region. Licensed under Creative Commons Attribution 4.0 (CC BY 4.0), https://creativecommons.org/licenses/by/4.0/. Changed for Prep Stick: limited to the region and to current places (towns, hospitals, schools, peaks, lakes, parks, and other named places), sorted into kinds, with region and country names added. GeoNames provides the data \"as is\", without warranty or any representation of accuracy, timeliness, or completeness, and its lists can be out of date.\n");
    }
    if let Some(o) = sources.get("osm_pois") {
        let source = o["source"].as_str().unwrap_or("an OpenStreetMap extract");
        let date = o["pbf_downloaded"]
            .as_str()
            .map(|d| format!(", downloaded {d}"))
            .unwrap_or_default();
        md.push_str(&format!(
            "- Hospitals, clinics, pharmacies, gas stations, police and fire stations, shelters, and drinking water in place search: OpenStreetMap data from {source}{date}, © OpenStreetMap contributors. A derived database, available under the ODbL 1.0, https://opendatacommons.org/licenses/odbl/1-0/.\n"
        ));
    }
    if let Some(r) = sources.get("roads") {
        let source = r["source"].as_str().unwrap_or("an OpenStreetMap extract");
        let date = r["pbf_downloaded"]
            .as_str()
            .map(|d| format!(", downloaded {d}"))
            .unwrap_or_default();
        md.push_str(&format!(
            "- Road graph for directions: OpenStreetMap data from {source}{date}, © OpenStreetMap contributors. A derived database, available under the ODbL 1.0, https://opendatacommons.org/licenses/odbl/1-0/.\n"
        ));
    }
    md.push_str(&method_md(region, built, max_zoom, sources));
    md
}

/// ODbL 1.0 section 4.6: how the add-on's files were made, from `sources` (a missing
/// field is left out, never printed as unknown).
fn method_md(
    region: &CatalogRegion,
    built: &str,
    max_zoom: u8,
    sources: &BTreeMap<String, Value>,
) -> String {
    let id = &region.id;
    let mut md = format!(
        "\n### How these files were made\n\nThese files change OpenStreetMap data: cut to this region, filtered, and stored in other formats. The ODbL 1.0 (section 4.6) asks for the method, so here it is. Built {built} with map-build, Prep Stick's map build tool: `map-build extract-region {id}`.\n\n"
    );
    if let Some(p) = sources.get("protomaps") {
        let boxes = region
            .boxes
            .iter()
            .map(|b| format!("[{}, {}, {}, {}]", b[0], b[1], b[2], b[3]))
            .collect::<Vec<_>>()
            .join("; ");
        md.push_str(&format!(
            "- Map tiles (`basemap-{id}.pmtiles`): cut with `pmtiles extract` (go-pmtiles, https://github.com/protomaps/go-pmtiles) from {}, with `--maxzoom={max_zoom}` and `--region` set to these boxes (west, south, east, north, in degrees): {boxes}. The tiles are copied as they are; only the area and the zoom levels are cut.{}\n",
            world::planet_build_md(p),
            world::planet_tail_md(p)
        ));
    }
    if let Some(g) = sources.get("geonames") {
        let osm = if sources.contains_key("osm_pois") {
            ", except the safety places below, which come from OpenStreetMap"
        } else {
            ""
        };
        md.push_str(&format!(
            "- Place search (`gazetteer-{id}.sqlite`): {}. A line is kept when its point is inside the boxes, its name is not marked \"(historical)\", and its feature class is one of the kinds listed above{osm}{}.\n",
            world::geonames_file_md(g),
            world::places_md(g)
        ));
    }
    if let Some(o) = sources.get("osm_pois") {
        md.push_str(&format!(
            "- Safety places in place search: {}, cut to the boxes with `osmium extract`, read with GDAL's OpenStreetMap driver (`ogr2ogr`: points and areas with an amenity, healthcare, emergency, social_facility or man_made tag, or natural=spring), and sorted into hospitals, clinics, pharmacies, gas stations, police and fire stations, shelters, and drinking water{}.\n",
            extract_md(o),
            world::places_md(o)
        ));
    }
    if let Some(r) = sources.get("roads") {
        md.push_str(&format!(
            "- Road graph for directions (`roads-{id}.bin`): {}, cut to the boxes with `osmium extract`, ways tagged highway kept with `osmium tags-filter w/highway`, split at junctions, with one contraction hierarchy for driving and one for walking (fast_paths, https://github.com/easbar/fast_paths).\n",
            extract_md(r)
        ));
    }
    md
}

/// An OSM extract (a `sources` entry with `source` and `pbf_downloaded`):
/// "<source>, downloaded <date>".
fn extract_md(e: &Value) -> String {
    let source = e["source"].as_str().unwrap_or("an OpenStreetMap extract");
    match e["pbf_downloaded"].as_str() {
        Some(d) => format!("{source}, downloaded {d}"),
        None => source.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn catalog() -> Catalog {
        Catalog::load(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/regions.json"
        )))
        .unwrap()
    }

    #[test]
    fn catalog_lists_15_world_regions_and_50_states() {
        let c = catalog();
        assert_eq!(c.regions.iter().filter(|r| r.group == "world").count(), 15);
        let states: Vec<_> = c.regions.iter().filter(|r| r.group == "us-state").collect();
        assert_eq!(states.len(), 50);
        assert!(states.iter().all(|s| s.id.starts_with("us-")
            && s.geofabrik.as_deref().is_some_and(|g| {
                g.starts_with("https://download.geofabrik.de/north-america/us/")
            })));
        // Add-ons moved to a newer build when 20261115 was deleted; the world
        // overview keeps its cached 20261115 extract
        // (docs/decisions/2026-12-02-protomaps-build-20261201.md).
        assert_eq!(c.protomaps_build, "20261201");
        assert_eq!(world::PROTOMAPS_BUILD, "20261115");
        assert_eq!(c.max_zoom, 15, "street level with buildings");
        let nc = c.get("us-nc").unwrap();
        assert_eq!(nc.name, "North Carolina");
        assert!(nc.contains(35.78, -78.64), "Raleigh");
        assert!(nc.contains(35.6, -82.55), "Asheville");
        let nordic = c.get("nordic-baltic").unwrap();
        assert!(nordic.contains(64.13, -21.9), "Reykjavik");
        assert!(
            !nordic.contains(55.95, -3.19),
            "Edinburgh is between the boxes"
        );
        // North America stops at z13; every other region is street level.
        let na = c.get("north-america").unwrap();
        assert_eq!(c.zoom_for(na), 13);
        assert!(
            c.regions
                .iter()
                .all(|r| r.id == na.id || c.zoom_for(r) == 15)
        );
        for (lat, lon, place) in [
            (43.65, -79.38, "Toronto"),
            (61.22, -149.9, "Anchorage"),
            (51.88, -176.66, "Adak"),
            (21.31, -157.86, "Honolulu"),
            (19.43, -99.13, "Mexico City"),
            (8.98, -79.52, "Panama City"),
            (18.47, -66.11, "San Juan"),
            (12.11, -68.93, "Willemstad"),
            (10.65, -61.51, "Port of Spain"),
            (32.29, -64.78, "Hamilton, Bermuda"),
            (82.5, -62.3, "Alert"),
            (64.18, -51.69, "Nuuk"),
        ] {
            assert!(na.contains(lat, lon), "{place}");
        }
        for (lat, lon, place) in [
            (10.48, -66.9, "Caracas"),
            (10.96, -74.8, "Barranquilla"),
            (64.15, -21.94, "Reykjavik"),
            (65.68, -18.09, "Akureyri"),
        ] {
            assert!(!na.contains(lat, lon), "{place}");
        }
        let nz = c.get("new-zealand").unwrap();
        assert!(nz.contains(-41.29, 174.78));
        assert!(
            nz.geofabrik.is_some(),
            "safety places and roads with --roads"
        );
        for r in &c.regions {
            assert!(r.expected_bytes.is_some(), "{} has no size", r.id);
            assert!(
                !r.name.contains('\u{2014}')
                    && !r.note.as_deref().unwrap_or("").contains('\u{2014}')
            );
        }
    }

    #[test]
    fn catalog_text_is_one_region_per_line_and_reads_back() {
        let c = catalog();
        let text = c.to_text().unwrap();
        assert_eq!(text.lines().count(), c.regions.len() + 8);
        let back: Catalog = serde_json::from_str(&text).unwrap();
        assert_eq!(back.regions.len(), c.regions.len());
        assert_eq!(back.to_text().unwrap(), text);
        // The file in the repo is in this form.
        let file =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/regions.json")).unwrap();
        assert_eq!(file, text);
    }

    #[test]
    fn catalog_check_refuses_bad_entries() {
        let mut c = catalog();
        c.regions.push(c.regions[0].clone());
        assert!(c.check().unwrap_err().to_string().contains("twice"));
        let mut c = catalog();
        c.regions[0].id = "world".into();
        assert!(c.check().is_err());
        let mut c = catalog();
        c.regions[0].boxes = vec![[10.0, 0.0, 5.0, 1.0]];
        assert!(c.check().is_err());
        let mut c = catalog();
        c.regions[0].id = "Bad Id".into();
        assert!(c.check().is_err());
        for z in [0, 16] {
            let mut c = catalog();
            c.regions[0].max_zoom = Some(z);
            assert!(c.check().unwrap_err().to_string().contains("max_zoom"));
        }
    }

    #[test]
    fn a_region_can_stop_below_the_catalog_zoom() {
        let mut c = catalog();
        let i = c.regions.iter().position(|r| r.id == "us-nc").unwrap();
        c.regions[i].max_zoom = Some(13);
        c.check().unwrap();
        assert_eq!(c.zoom_for(&c.regions[i]), 13);
        assert_eq!(c.zoom_for(c.get("us-sc").unwrap()), c.max_zoom);
        // Written on the region's own line (North America already has one), and
        // read back.
        let text = c.to_text().unwrap();
        let lines: Vec<&str> = text
            .lines()
            .filter(|l| l.trim_start().starts_with("{\"id\"") && l.contains("\"max_zoom\""))
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("\"id\":\"north-america\""));
        assert!(lines[1].contains("\"id\":\"us-nc\"") && lines[1].contains("\"max_zoom\":13"));
        let back: Catalog = serde_json::from_str(&text).unwrap();
        assert_eq!(back.zoom_for(back.get("us-nc").unwrap()), 13);
    }

    #[test]
    fn measuring_at_a_zoom_keeps_the_zoom_with_the_size() {
        let c = catalog();
        let mut r = c.get("us-nc").unwrap().clone();
        r.max_zoom = None;
        assert_eq!(measure_zoom(&mut r, 15, None), 15);
        assert_eq!(r.max_zoom, None);
        // --max-zoom 13 --only us-nc: that region is now a z13 region; the
        // catalog's zoom (and every other region) stays as it was.
        assert_eq!(measure_zoom(&mut r, 15, Some(13)), 13);
        assert_eq!(r.max_zoom, Some(13));
        // Measured again without --max-zoom: at its own zoom.
        assert_eq!(measure_zoom(&mut r, 15, None), 13);
        // Back to the catalog's zoom.
        assert_eq!(measure_zoom(&mut r, 15, Some(15)), 15);
        assert_eq!(r.max_zoom, None);
    }

    #[test]
    fn boxes_become_a_multipolygon_and_a_tag() {
        let c = catalog();
        let n = c.get("nordic-baltic").unwrap();
        let g = n.geojson();
        assert_eq!(g["type"], "MultiPolygon");
        assert_eq!(g["coordinates"].as_array().unwrap().len(), n.boxes.len());
        assert_eq!(g["coordinates"][0][0][0], g["coordinates"][0][0][4]);
        assert_eq!(n.bbox(), [-24.6, 53.8, 31.6, 71.2]);
        assert_eq!(n.boxes_tag().len(), 8);
        assert_ne!(n.boxes_tag(), c.get("africa").unwrap().boxes_tag());
    }

    #[test]
    fn dry_run_sizes_parse() {
        let log = "extract.go:612: Extract transferred 663 MB (overfetch 0.05) for an archive size of 634 MB\n";
        assert_eq!(parse_dry_run(log), Some(634_000_000));
        assert_eq!(
            parse_dry_run("for an archive size of 4.6 GB"),
            Some(4_600_000_000)
        );
        assert_eq!(parse_dry_run("nothing"), None);
        assert_eq!(human(796_367_096), "796 MB");
        assert_eq!(human(36_000_000_000), "36.0 GB");
    }

    #[test]
    fn geonames_features_by_class_and_code() {
        assert_eq!(kind_for("S", "HSP", 0), Some("hospital"));
        assert_eq!(kind_for("S", "HSPC", 0), Some("clinic"));
        assert_eq!(kind_for("S", "FIRE", 0), Some("fire_station"));
        assert_eq!(kind_for("H", "SPNG", 0), Some("spring"));
        assert_eq!(kind_for("H", "WLL", 0), Some("water_source"));
        assert_eq!(kind_for("H", "WLLQ", 0), None, "abandoned well");
        assert_eq!(kind_for("T", "PK", 0), Some("peak"));
        assert_eq!(kind_for("P", "PPL", 0), Some("hamlet"));
        assert_eq!(kind_for("P", "PPL", 250_000), Some("city"));
        assert_eq!(kind_for("P", "PPLA2", 0), Some("town"));
        assert_eq!(kind_for("P", "PPLQ", 900), None);
        assert_eq!(kind_for("S", "CH", 0), None, "churches are not listed");
        assert_eq!(kind_for("A", "ADM2", 0), None);
    }

    #[test]
    fn parses_lines_inside_the_region_only() {
        let c = catalog();
        let nc = c.get("us-nc").unwrap();
        let countries: HashMap<String, String> = [("US".into(), "United States".into())].into();
        let admin1: HashMap<String, String> = [("US.NC".into(), "North Carolina".into())].into();
        let mission = "4460243\tMission Hospital\tMission Hospital\t\t35.57594\t-82.54999\tS\tHSP\tUS\t\tNC\t021\t\t\t0\t\t650\tAmerica/New_York\t2020-01-01";
        let f = parse_feature(mission, nc, &countries, &admin1, false).unwrap();
        assert_eq!((f.name.as_str(), f.kind), ("Mission Hospital", "hospital"));
        assert_eq!(f.area, "North Carolina, United States");
        assert_eq!(
            f.importance,
            prepstick_maps::gazetteer::importance("hospital")
        );
        let paris = "2988507\tParis\tParis\t\t48.85341\t2.3488\tP\tPPLC\tFR\t\t11\t75\t751\t75056\t2138551\t\t42\tEurope/Paris\t2024-09-05";
        assert!(
            parse_feature(paris, nc, &countries, &admin1, false).is_none(),
            "outside"
        );
        let church = mission.replace("\tS\tHSP\t", "\tS\tCH\t");
        assert!(parse_feature(&church, nc, &countries, &admin1, false).is_none());
        assert!(parse_feature("short\tline", nc, &countries, &admin1, false).is_none());
        // GNIS marks closed places in the name, not the code.
        let highland = mission.replace("Mission Hospital", "Highland Hospital (Historical)");
        assert!(parse_feature(&highland, nc, &countries, &admin1, false).is_none());
        let school = mission
            .replace("Mission Hospital", "Oak Grove School (historical)")
            .replace("\tS\tHSP\t", "\tS\tSCH\t");
        assert!(parse_feature(&school, nc, &countries, &admin1, false).is_none());
        // With safety places from OSM, GeoNames hospitals are left out; peaks stay.
        assert!(parse_feature(mission, nc, &countries, &admin1, true).is_none());
        let peak = mission
            .replace("Mission Hospital", "Mount Mitchell")
            .replace("\tS\tHSP\t", "\tT\tPK\t");
        assert_eq!(
            parse_feature(&peak, nc, &countries, &admin1, true).map(|f| f.kind),
            Some("peak")
        );
    }

    #[test]
    fn default_steps_add_roads_with_roads_or_pbf() {
        assert_eq!(
            steps_to_run(&[], false),
            [Step::Basemap, Step::Gazetteer, Step::Manifest]
        );
        assert_eq!(
            steps_to_run(&[], true),
            [Step::Basemap, Step::Gazetteer, Step::Roads, Step::Manifest]
        );
        assert_eq!(
            steps_to_run(&[Step::Manifest, Step::Gazetteer, Step::Manifest], true),
            [Step::Gazetteer, Step::Manifest]
        );
        assert_eq!(source_file_kind("osm_pois"), Some("gazetteer"));
        assert_eq!(source_file_kind("protomaps"), Some("basemap"));
        assert_eq!(source_file_kind("other"), None);
    }

    #[test]
    fn region_file_is_protomaps_with_boxes_component_and_credits() {
        let c = catalog();
        let nc = c.get("us-nc").unwrap();
        let mut sources = BTreeMap::new();
        sources.insert(
            "protomaps".to_string(),
            json!({ "build": "20261115", "schema_version": "4.15.2" }),
        );
        sources.insert("geonames".to_string(), json!({ "places": 10 }));
        sources.insert(
            "roads".to_string(),
            json!({ "source": "https://download.geofabrik.de/north-america/us/north-carolina-latest.osm.pbf", "pbf_downloaded": "2026-11-05" }),
        );
        let v = region_json(nc, "20261115", 15, &BTreeMap::new(), &sources);
        assert_eq!(v["schema"], prepstick_maps::SCHEMA_PROTOMAPS);
        assert_eq!(v["overview"], false);
        assert_eq!(v["component"], "map-us-nc");
        assert_eq!(v["boxes"][0][0], nc.boxes[0][0]);
        let md = v["credits_md"].as_str().unwrap();
        assert!(md.starts_with("## Region add-on: North Carolina\n\n"));
        assert!(md.contains("daily build 20261115, basemap schema 4.15.2"));
        assert!(
            md.contains("ODbL") && md.contains("CC BY 4.0") && md.contains("downloaded 2026-11-05")
        );
        assert!(!md.contains('\u{2014}') && !md.contains('\u{2013}'));
        // The app reads the same file.
        assert_eq!(v["safety_pois"], false);
        assert!(!md.contains("Hospitals, clinics"));
        // ODbL 4.6: how the files were made, from the fields recorded.
        let built = v["built"].as_str().unwrap();
        assert!(md.contains(&format!(
            "### How these files were made\n\nThese files change OpenStreetMap data: cut to this region, filtered, and stored in other formats. The ODbL 1.0 (section 4.6) asks for the method, so here it is. Built {built} with map-build, Prep Stick's map build tool: `map-build extract-region us-nc`.\n\n"
        )));
        let first = nc.boxes[0];
        assert!(md.contains(&format!(
            "- Map tiles (`basemap-us-nc.pmtiles`): cut with `pmtiles extract` (go-pmtiles, https://github.com/protomaps/go-pmtiles) from the Protomaps daily planet build 20261115, with `--maxzoom=15` and `--region` set to these boxes (west, south, east, north, in degrees): [{}, {}, {}, {}]",
            first[0], first[1], first[2], first[3]
        )));
        assert!(md.contains("(https://github.com/protomaps/basemaps, basemap schema 4.15.2).\n"));
        assert!(md.contains("- Place search (`gazetteer-us-nc.sqlite`): GeoNames. A line is kept when its point is inside the boxes, its name is not marked \"(historical)\", and its feature class is one of the kinds listed above; 10 places.\n"));
        assert!(md.contains("- Road graph for directions (`roads-us-nc.bin`): https://download.geofabrik.de/north-america/us/north-carolina-latest.osm.pbf, downloaded 2026-11-05, cut to the boxes with `osmium extract`, ways tagged highway kept with `osmium tags-filter w/highway`"));
        assert!(!md.contains("Safety places in place search"));
        assert!(!md.contains("unknown") && !md.contains("()") && !md.contains("Result:"));
        sources.insert(
            "osm_pois".to_string(),
            json!({ "source": "https://download.geofabrik.de/north-america/us/north-carolina-latest.osm.pbf", "places": 5 }),
        );
        let v = region_json(nc, "20261115", 15, &BTreeMap::new(), &sources);
        assert_eq!(v["safety_pois"], true);
        assert!(
            v["credits_md"]
                .as_str()
                .unwrap()
                .contains("Hospitals, clinics")
        );
        let md = v["credits_md"].as_str().unwrap();
        assert!(md.contains(
            ", except the safety places below, which come from OpenStreetMap; 10 places.\n"
        ));
        assert!(md.contains("- Safety places in place search: https://download.geofabrik.de/north-america/us/north-carolina-latest.osm.pbf, cut to the boxes with `osmium extract`, read with GDAL's OpenStreetMap driver"));
        assert!(md.contains("shelters, and drinking water; 5 places.\n"));
        let meta: prepstick_maps::RegionMeta = serde_json::from_value(v).unwrap();
        assert_eq!(meta.boxes, nc.boxes);
        assert!(!meta.overview);
        assert_eq!(meta.safety_pois, Some(true));
    }

    #[test]
    fn method_names_the_planet_build_boxes_and_result() {
        // The fields North America's build recorded on 2026-12-02.
        let c = catalog();
        let na = c.get("north-america").unwrap();
        let mut sources = BTreeMap::new();
        sources.insert(
            "protomaps".to_string(),
            json!({
                "build": "20261201",
                "url": "https://build.protomaps.com/20261201.pmtiles",
                "schema_version": "4.15.2",
                "planet_bytes": 139_983_903_117u64,
                "planet_b3sum": "b852df11153fb74e75d200b2eb8ec216d5f886401fc3bc18883fb3a3387ce58f",
                "max_zoom": 13,
                "extract_bytes": 8_996_928_600u64,
                "extract_sha256": "34063b24da1733c10d1565f406e62d8bb3b6073df782a503dde423b632b2edfb",
            }),
        );
        sources.insert(
            "geonames".to_string(),
            json!({
                "file": "https://download.geonames.org/export/dump/allCountries.zip",
                "downloaded": "2026-12-02",
                "zip_sha256": "17a2f5ffbb46976a505ed0b050d84a8bfbc007da41822abb1a96213b8f72447b",
                "places": 1_772_513,
            }),
        );
        let md = credits_md(na, "2026-12-02", 13, &sources);
        assert!(md.contains("`map-build extract-region north-america`"));
        assert!(md.contains("from the Protomaps daily planet build 20261201, https://build.protomaps.com/20261201.pmtiles (139,983,903,117 bytes, BLAKE3 b852df11153fb74e75d200b2eb8ec216d5f886401fc3bc18883fb3a3387ce58f), with `--maxzoom=13` and `--region` set to these boxes (west, south, east, north, in degrees): [-180, 24, -52, 60]; [-180, 60, -61, 75]; "));
        assert!(md.contains("[-160.6, 18.8, -154.7, 22.4]; [-73.5, 67, -11, 84]; [-61, 59.5, -25, 67]. The tiles are copied as they are; only the area and the zoom levels are cut."));
        assert!(md.contains("Result: 8,996,928,600 bytes, SHA-256 34063b24da1733c10d1565f406e62d8bb3b6073df782a503dde423b632b2edfb.\n"));
        assert!(md.contains("- Place search (`gazetteer-north-america.sqlite`): GeoNames https://download.geonames.org/export/dump/allCountries.zip, downloaded 2026-12-02 (SHA-256 17a2f5ffbb46976a505ed0b050d84a8bfbc007da41822abb1a96213b8f72447b). A line is kept when"));
        assert!(md.contains("; 1,772,513 places.\n"));
        assert!(!md.contains("Road graph") && !md.contains("Safety places"));
        assert!(!md.contains('\u{2014}') && !md.contains('\u{2013}') && !md.contains("unknown"));
    }
}
