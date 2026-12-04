//! `map-build`: builds one offline map region pack into a `maps/` folder.
//!
//! It drives external tools (install with Homebrew: `gdal`, `osmium-tool`,
//! `tippecanoe`, `pmtiles`, `openjdk@21`; plus the Planetiler jar) and does the
//! glue in Rust: Terrain-RGB encoding, contour attributes, OSM classification, the
//! gazetteer, and the attribution files. Steps can run one at a time; each reads
//! the previous steps' files from the work folder. See `docs/maps.md`.
//!
//! Network access happens here, at build time only (Geofabrik, USGS 3DEP, FEMA,
//! Natural Earth, Protomaps, GeoNames). The app never downloads anything.
//!
//! `map-build world` builds the world overview pack instead (see [`world`]), and
//! `map-build extract-region <id>` a region add-on from the catalog (see [`addon`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};
use clap::{Parser, ValueEnum};
use prepstick_maps::GazetteerWriter;
use serde_json::{Value, json};

mod addon;
mod osm;
mod roads;
mod terrain;
mod world;

#[derive(Debug, Clone, Copy)]
pub struct Bbox {
    pub w: f64,
    pub s: f64,
    pub e: f64,
    pub n: f64,
}

impl Bbox {
    fn grow(self, d: f64) -> Self {
        Self {
            w: self.w - d,
            s: self.s - d,
            e: self.e + d,
            n: self.n + d,
        }
    }
    fn contains(&self, lon: f64, lat: f64) -> bool {
        lon >= self.w && lon <= self.e && lat >= self.s && lat <= self.n
    }
    fn csv(&self) -> String {
        format!("{},{},{},{}", self.w, self.s, self.e, self.n)
    }
}

fn parse_bbox(s: &str) -> Result<Bbox, String> {
    let v: Vec<f64> = s
        .split(',')
        .map(|p| p.trim().parse::<f64>().map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    let [w, s, e, n] = v[..] else {
        return Err("bbox is west,south,east,north".into());
    };
    if !(w < e
        && s < n
        && (-180.0..=180.0).contains(&w)
        && (-180.0..=180.0).contains(&e)
        && (-85.0..=85.0).contains(&s)
        && (-85.0..=85.0).contains(&n))
    {
        return Err("bbox is west,south,east,north in degrees".into());
    }
    Ok(Bbox { w, s, e, n })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
enum Step {
    /// Clip the Geofabrik extract to the bbox (osmium).
    Clip,
    /// Vector basemap (Planetiler, profile/prepstick.yml).
    Basemap,
    /// Download and clip the USGS 3DEP 1/3 arc-second DEM.
    Dem,
    /// 40 ft / 200 ft contour lines (gdal_contour + tippecanoe).
    Contours,
    /// Terrain-RGB elevation tiles for hillshade and elevation readout.
    Terrain,
    /// OSM points and areas for overlays and the gazetteer (ogr2ogr).
    Osm,
    /// FEMA flood zones, FEMA shelter sites, OSM hospitals and water (tippecanoe).
    Overlays,
    /// Place names in SQLite FTS5.
    Gazetteer,
    /// Road graph for offline directions (osmium + contraction hierarchies).
    Roads,
    /// region-<id>.json and ATTRIBUTION.md.
    Manifest,
}

const ALL: &[Step] = &[
    Step::Clip,
    Step::Basemap,
    Step::Dem,
    Step::Contours,
    Step::Terrain,
    Step::Osm,
    Step::Overlays,
    Step::Gazetteer,
    Step::Roads,
    Step::Manifest,
];

#[derive(Parser, Debug)]
#[command(about = "Build an offline map region pack for Prep Stick")]
struct Cli {
    /// Region id used in file names, for example `buncombe-nc`.
    #[arg(long)]
    region: String,
    /// Display name, for example "Buncombe County, NC".
    #[arg(long)]
    name: String,
    /// west,south,east,north in degrees.
    #[arg(long, value_parser = parse_bbox, allow_hyphen_values = true)]
    bbox: Bbox,
    /// Geofabrik .osm.pbf extract that covers the bbox.
    #[arg(long)]
    pbf: Option<PathBuf>,
    /// Output maps folder.
    #[arg(long, default_value = "dev-stick/maps")]
    out: PathBuf,
    /// Downloads and intermediates (gitignored).
    #[arg(long, default_value = "tools/map-build/out")]
    work: PathBuf,
    /// Planetiler jar (default: <work>/downloads/planetiler.jar, downloaded if missing).
    #[arg(long)]
    planetiler: Option<PathBuf>,
    /// Java 21+ for Planetiler.
    #[arg(long, default_value = "java")]
    java: String,
    /// Land polygons (zip or shapefile). Default: OSM land polygons in <work>/downloads
    /// if present, else Natural Earth 10m land (downloaded if missing).
    #[arg(long)]
    land: Option<PathBuf>,
    /// Steps to run, comma separated. Default: all.
    #[arg(long, value_delimiter = ',')]
    steps: Vec<Step>,
    #[arg(long, default_value_t = 13)]
    max_zoom: u8,
}

struct Ctx {
    cli: Cli,
    dir: PathBuf,
    downloads: PathBuf,
}

/// Run a command; fail with its name when it exits non-zero.
pub fn run(cmd: &mut Command) -> anyhow::Result<()> {
    let shown = format!("{cmd:?}");
    let status = cmd
        .status()
        .with_context(|| format!("could not start {shown} (is it installed?)"))?;
    if !status.success() {
        bail!("{shown} failed with {status}");
    }
    Ok(())
}

fn fetch(url: &str, dest: &Path) -> anyhow::Result<()> {
    if dest.is_file() {
        return Ok(());
    }
    eprintln!("downloading {url}");
    let part = dest.with_extension("part");
    run(Command::new("curl")
        .args(["-fsSL", "--retry", "3", "--max-time", "3600", "-o"])
        .arg(&part)
        .arg(url))?;
    std::fs::rename(&part, dest)?;
    Ok(())
}

fn url_ok(url: &str) -> bool {
    Command::new("curl")
        .args(["-fsSI", "--max-time", "30", url])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn file_size(p: &Path) -> u64 {
    p.metadata().map(|m| m.len()).unwrap_or(0)
}

impl Ctx {
    fn work(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    fn out(&self, kind: &str, ext: &str) -> PathBuf {
        self.cli
            .out
            .join(format!("{kind}-{}.{ext}", self.cli.region))
    }

    /// Per-source build notes, kept across separate step runs.
    fn note(&self, key: &str, value: impl Into<String>) -> anyhow::Result<()> {
        let path = self.work("notes.json");
        let mut notes: BTreeMap<String, String> = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let value = value.into();
        eprintln!("  {key}: {value}");
        notes.insert(key.to_string(), value);
        std::fs::write(&path, serde_json::to_vec_pretty(&notes)?)?;
        Ok(())
    }
    fn notes(&self) -> BTreeMap<String, String> {
        std::fs::read(self.work("notes.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn clip(&self) -> anyhow::Result<()> {
        let pbf = self
            .cli
            .pbf
            .as_ref()
            .context("--pbf is needed for the clip step (a Geofabrik extract)")?;
        run(Command::new("osmium")
            .args(["extract", "--overwrite", "-b", &self.cli.bbox.csv()])
            .arg(pbf)
            .arg("-o")
            .arg(self.work("region.osm.pbf")))?;
        self.note(
            "osm",
            format!("{} clipped to {}", pbf.display(), self.cli.bbox.csv()),
        )
    }

    fn land_source(&self) -> anyhow::Result<PathBuf> {
        if let Some(p) = &self.cli.land {
            return Ok(p.clone());
        }
        let osm_land = self.downloads.join("land-polygons-split-4326.zip");
        if osm_land.is_file() {
            return Ok(osm_land);
        }
        let ne = self.downloads.join("ne_10m_land.zip");
        fetch(
            "https://naciscdn.org/naturalearth/10m/physical/ne_10m_land.zip",
            &ne,
        )?;
        Ok(ne)
    }

    fn basemap(&self) -> anyhow::Result<()> {
        let land = self.land_source()?;
        let land_vsi = if land.extension().is_some_and(|e| e == "zip") {
            let inner = if land.to_string_lossy().contains("land-polygons") {
                "land-polygons-split-4326/land_polygons.shp"
            } else {
                "ne_10m_land.shp"
            };
            format!("/vsizip/{}/{inner}", land.display())
        } else {
            land.display().to_string()
        };
        let b = self.cli.bbox;
        let land_shp = self.work("land.shp");
        run(Command::new("ogr2ogr")
            .args(["-overwrite", "-spat"])
            .args([b.w, b.s, b.e, b.n].map(|v| v.to_string()))
            .arg("-clipsrc")
            .args([b.w, b.s, b.e, b.n].map(|v| v.to_string()))
            .arg(&land_shp)
            .arg(&land_vsi))?;
        let jar = match &self.cli.planetiler {
            Some(j) => j.clone(),
            None => {
                let j = self.downloads.join("planetiler.jar");
                fetch(
                    "https://github.com/onthegomap/planetiler/releases/latest/download/planetiler.jar",
                    &j,
                )?;
                j
            }
        };
        let profile = Path::new(env!("CARGO_MANIFEST_DIR")).join("profile/prepstick.yml");
        let out = self.out("basemap", "pmtiles");
        run(Command::new(&self.cli.java)
            .arg("-Xmx4g")
            .arg("-jar")
            .arg(&jar)
            .arg("generate-custom")
            .arg(format!("--schema={}", profile.display()))
            .arg(format!(
                "--osm_file={}",
                self.work("region.osm.pbf").display()
            ))
            .arg(format!("--land_file={}", land_shp.display()))
            .arg(format!("--output={}", out.display()))
            .arg(format!("--maxzoom={}", self.cli.max_zoom))
            .arg(format!("--render_maxzoom={}", self.cli.max_zoom))
            .arg(format!("--bounds={}", b.csv()))
            .arg(format!(
                "--tmpdir={}",
                self.work("planetiler-tmp").display()
            ))
            .arg("--force"))?;
        let _ = std::fs::remove_dir_all(self.work("planetiler-tmp"));
        self.note(
            "earth",
            format!(
                "land polygons from {}",
                land.file_name().unwrap_or_default().to_string_lossy()
            ),
        )
    }

    /// USGS 3DEP 1/3 arc-second 1x1 degree tiles covering the bbox.
    fn dem(&self) -> anyhow::Result<()> {
        let b = self.cli.bbox.grow(0.03);
        let mut urls = Vec::new();
        for lat in (b.s.floor() as i32 + 1)..=(b.n.floor() as i32 + 1) {
            for lon in (b.w.floor() as i32)..=((b.e - 1e-9).floor() as i32) {
                let ns = if lat >= 0 {
                    format!("n{lat:02}")
                } else {
                    format!("s{:02}", -lat)
                };
                let ew = if lon < 0 {
                    format!("w{:03}", -lon)
                } else {
                    format!("e{lon:03}")
                };
                let url = format!(
                    "https://prd-tnm.s3.amazonaws.com/StagedProducts/Elevation/13/TIFF/current/{ns}{ew}/USGS_13_{ns}{ew}.tif"
                );
                if url_ok(&url) {
                    urls.push(format!("/vsicurl/{url}"));
                } else {
                    eprintln!("  no 3DEP tile at {url} (ocean or outside the US)");
                }
            }
        }
        if urls.is_empty() {
            self.note("dem", "skipped: no USGS 3DEP tiles cover this bbox")?;
            return Ok(());
        }
        let vrt = self.work("dem.vrt");
        run(Command::new("gdalbuildvrt")
            .arg("-q")
            .arg("-overwrite")
            .arg(&vrt)
            .args(&urls))?;
        run(Command::new("gdalwarp")
            .args(["-q", "-overwrite", "-te"])
            .args([b.w, b.s, b.e, b.n].map(|v| v.to_string()))
            .args([
                "-co",
                "COMPRESS=DEFLATE",
                "-co",
                "TILED=YES",
                "-co",
                "PREDICTOR=3",
            ])
            .arg(&vrt)
            .arg(self.work("dem.tif")))?;
        self.note(
            "dem",
            format!("USGS 3DEP 1/3 arc-second, {} tile(s)", urls.len()),
        )
    }

    fn contours(&self) -> anyhow::Result<()> {
        let dem = self.work("dem.tif");
        if !dem.is_file() {
            return self.note("contours", "skipped: no DEM");
        }
        let b = self.cli.bbox;
        // About 20 m cells: smoother lines than the 10 m source, still finer than a z13 pixel.
        let dem20 = self.work("dem20.tif");
        run(Command::new("gdalwarp")
            .args([
                "-q",
                "-overwrite",
                "-r",
                "average",
                "-tr",
                "0.000185185185",
                "0.000185185185",
                "-te",
            ])
            .args([b.w, b.s, b.e, b.n].map(|v| v.to_string()))
            .arg(&dem)
            .arg(&dem20))?;
        let feet = self.work("dem20ft.tif");
        run(Command::new("gdal_translate")
            .args([
                "-q",
                "-ot",
                "Float32",
                "-scale",
                "0",
                "1",
                "0",
                "3.280839895",
            ])
            .arg(&dem20)
            .arg(&feet))?;
        let raw = self.work("contours-raw.geojsons");
        let _ = std::fs::remove_file(&raw);
        run(Command::new("gdal_contour")
            .args(["-q", "-i", "40", "-a", "ele_ft", "-f", "GeoJSONSeq"])
            .arg(&feet)
            .arg(&raw))?;
        // Integer feet, a 200 ft index flag, and per-feature zooms for tippecanoe:
        // index lines from z10, every 40 ft line from z12.
        let lines = self.work("contours.geojsons");
        let mut w = osm::SeqWriter::create(&lines)?;
        let text = std::fs::read_to_string(&raw)?;
        for line in text.lines() {
            let line = line.trim_start_matches('\u{1e}').trim();
            if line.is_empty() {
                continue;
            }
            let mut v: Value = serde_json::from_str(line)?;
            let ft = v["properties"]["ele_ft"].as_f64().unwrap_or(0.0).round() as i64;
            let idx = ft % 200 == 0;
            v["properties"] = json!({ "ele_ft": ft, "idx": idx });
            let f = json!({ "type": "Feature", "geometry": v["geometry"], "properties": v["properties"],
                "tippecanoe": { "minzoom": if idx { 10 } else { 12 } } });
            w.write_feature(&f)?;
        }
        let n = w.finish()?;
        let _ = std::fs::remove_file(&raw);
        run(Command::new("tippecanoe")
            .args(["-q", "--force", "-l", "contours", "-Z", "10", "-z"])
            .arg(self.cli.max_zoom.to_string())
            .args([
                "--no-feature-limit",
                "--no-tile-size-limit",
                "--simplification=4",
            ])
            .args([
                "--attribution",
                "USGS 3DEP (public domain)",
                "-n",
                "Contours",
            ])
            .arg("-o")
            .arg(self.out("contours", "pmtiles"))
            .arg(&lines))?;
        self.note(
            "contours",
            format!("{n} lines, 40 ft interval, 200 ft index"),
        )
    }

    fn terrain(&self) -> anyhow::Result<()> {
        let dem = self.work("dem.tif");
        if !dem.is_file() {
            return self.note("hillshade", "skipped: no DEM");
        }
        let mb = self.work("hillshade.mbtiles");
        let stats = terrain::build_mbtiles(
            &dem,
            self.cli.bbox,
            5,
            self.cli.max_zoom,
            &self.dir,
            &mb,
            "USGS 3DEP (public domain)",
        )?;
        let out = self.out("hillshade", "pmtiles");
        let _ = std::fs::remove_file(&out);
        run(Command::new("pmtiles").arg("convert").arg(&mb).arg(&out))?;
        self.note(
            "hillshade",
            format!(
                "{} Terrain-RGB tiles, z5 to z{}",
                stats.tiles, self.cli.max_zoom
            ),
        )
    }

    fn osm(&self) -> anyhow::Result<()> {
        let conf = Path::new(env!("CARGO_MANIFEST_DIR")).join("profile/osmconf.ini");
        let pbf = self.work("region.osm.pbf");
        let filter = "amenity IS NOT NULL OR \"natural\" IS NOT NULL OR place IS NOT NULL OR healthcare IS NOT NULL OR emergency IS NOT NULL OR social_facility IS NOT NULL OR man_made IS NOT NULL";
        for (layer, file, extra) in [
            ("points", "osm-points.geojsons", ""),
            (
                "multipolygons",
                "osm-areas.geojsons",
                " OR landuse = 'reservoir'",
            ),
        ] {
            let out = self.work(file);
            let _ = std::fs::remove_file(&out);
            run(Command::new("ogr2ogr")
                .args(["-f", "GeoJSONSeq", "-oo"])
                .arg(format!("CONFIG_FILE={}", conf.display()))
                .arg("-where")
                .arg(format!("{filter}{extra}"))
                .arg(&out)
                .arg(&pbf)
                .arg(layer))?;
        }
        self.note("osm_features", "points and areas extracted")
    }

    /// Page through an ArcGIS REST layer as GeoJSON. `None` when it cannot be reached.
    fn arcgis(
        &self,
        layer: &str,
        where_: &str,
        fields: &str,
        extra: &str,
    ) -> anyhow::Result<Option<Vec<Value>>> {
        let b = self.cli.bbox;
        let mut out = Vec::new();
        let page = 1000;
        for offset in (0..).step_by(page) {
            let url = format!(
                "{layer}/query?where={}&geometry={},{},{},{}&geometryType=esriGeometryEnvelope&inSR=4326&spatialRel=esriSpatialRelIntersects&outFields={fields}&outSR=4326&f=geojson&resultOffset={offset}&resultRecordCount={page}{extra}",
                pct(where_),
                b.w,
                b.s,
                b.e,
                b.n
            );
            let o = Command::new("curl")
                .args(["-fsSL", "--retry", "3", "--max-time", "300", &url])
                .output()?;
            if !o.status.success() {
                eprintln!(
                    "  {layer} failed: {}",
                    String::from_utf8_lossy(&o.stderr).trim()
                );
                return Ok(None);
            }
            let v: Value = match serde_json::from_slice(&o.stdout) {
                Ok(v) => v,
                Err(_) => return Ok(None),
            };
            if v.get("error").is_some() {
                eprintln!("  {layer} error: {}", v["error"]);
                return Ok(None);
            }
            let feats = v["features"].as_array().cloned().unwrap_or_default();
            let n = feats.len();
            out.extend(feats);
            let more = v["exceededTransferLimit"].as_bool().unwrap_or(false)
                || v["properties"]["exceededTransferLimit"]
                    .as_bool()
                    .unwrap_or(false);
            if n == 0 || (!more && n < page) {
                break;
            }
        }
        Ok(Some(out))
    }

    fn overlays(&self) -> anyhow::Result<()> {
        let b = self.cli.bbox;
        let mut layers: Vec<(&str, PathBuf)> = Vec::new();

        // FEMA National Flood Hazard Layer: special flood hazard areas and 0.2% zones.
        let flood = self.work("flood.geojsons");
        match self.arcgis(
            "https://hazards.fema.gov/arcgis/rest/services/public/NFHL/MapServer/28",
            "SFHA_TF='T' OR ZONE_SUBTY LIKE '0.2 PCT%'",
            "FLD_ZONE,ZONE_SUBTY,SFHA_TF",
            "&geometryPrecision=6&maxAllowableOffset=0.00003",
        )? {
            Some(feats) => {
                let mut w = osm::SeqWriter::create(&flood)?;
                for f in &feats {
                    let p = &f["properties"];
                    let sub = p["ZONE_SUBTY"].as_str().unwrap_or("");
                    let kind = if sub.contains("FLOODWAY") {
                        "floodway"
                    } else if p["SFHA_TF"] == "T" {
                        "1pct"
                    } else {
                        "0.2pct"
                    };
                    w.write(
                        &f["geometry"],
                        json!({ "kind": kind, "zone": p["FLD_ZONE"] }),
                    )?;
                }
                let n = w.finish()?;
                self.note("flood_zones", format!("FEMA NFHL: {n} areas"))?;
                layers.push(("flood_zones", flood));
            }
            None => self.note("flood_zones", "skipped: FEMA NFHL not reachable")?,
        }

        // FEMA National Shelter System shelter sites (listed facilities, not open status).
        let fema_shelters = self.work("fema-shelters.geojsons");
        match self.arcgis(
            "https://gis.fema.gov/arcgis/rest/services/NSS/FEMA_NSS/MapServer/5",
            "1=1",
            "shelter_name,city,evacuation_capacity",
            "",
        )? {
            Some(feats) => {
                let mut w = osm::SeqWriter::create(&fema_shelters)?;
                for f in &feats {
                    let p = &f["properties"];
                    let name = p["shelter_name"]
                        .as_str()
                        .unwrap_or("Shelter site")
                        .trim()
                        .to_string();
                    w.write(&f["geometry"], json!({ "kind": "shelter", "name": title_case(&name), "source": "FEMA NSS", "capacity": p["evacuation_capacity"] }))?;
                }
                let n = w.finish()?;
                self.note(
                    "shelters_fema",
                    format!("FEMA National Shelter System: {n} sites"),
                )?;
            }
            None => {
                let _ = std::fs::remove_file(&fema_shelters);
                self.note("shelters_fema", "skipped: FEMA NSS not reachable")?;
            }
        }
        self.note(
            "hifld",
            "skipped: HIFLD Open (hospitals, shelters) was retired in 2025; hospitals come from OSM",
        )?;

        // OSM hospitals, shelters, water sources, and named water bodies.
        let mut shelters = osm::SeqWriter::create(&self.work("shelters.geojsons"))?;
        if fema_shelters.is_file() {
            for line in std::fs::read_to_string(&fema_shelters)?.lines() {
                let v: Value = serde_json::from_str(line)?;
                shelters.write(&v["geometry"], v["properties"].clone())?;
            }
        }
        let mut hospitals = osm::SeqWriter::create(&self.work("hospitals.geojsons"))?;
        let mut water_src = osm::SeqWriter::create(&self.work("water_sources.geojsons"))?;
        let mut water_bodies = osm::SeqWriter::create(&self.work("water_bodies.geojsons"))?;
        for (file, polygon) in [("osm-points.geojsons", false), ("osm-areas.geojsons", true)] {
            osm::read_seq(&self.work(file), polygon, |f| {
                if !b.contains(f.lon, f.lat) {
                    return;
                }
                let point = json!({ "type": "Point", "coordinates": [f.lon, f.lat] });
                let props = json!({ "kind": f.kind, "name": f.name, "source": "OSM" });
                let r = match f.kind {
                    "hospital" => hospitals.write(&point, props),
                    "shelter" => shelters.write(&point, props),
                    "drinking_water" | "water_source" | "spring" => water_src.write(&point, props),
                    "water" => water_bodies.write(&f.geometry, props),
                    _ => Ok(()),
                };
                if let Err(e) = r {
                    eprintln!("  write failed: {e}");
                }
            })?;
        }
        let counts = [
            ("shelters", shelters.finish()?),
            ("hospitals", hospitals.finish()?),
            ("water_sources", water_src.finish()?),
            ("water_bodies", water_bodies.finish()?),
        ];
        for (name, n) in counts {
            self.note(name, format!("{n} features"))?;
            layers.push((name, self.work(&format!("{name}.geojsons"))));
        }

        let mut cmd = Command::new("tippecanoe");
        cmd.args(["-q", "--force", "-Z", "8", "-z"])
            .arg(self.cli.max_zoom.to_string())
            .args([
                "-r1",
                "--no-feature-limit",
                "--no-tile-size-limit",
                "--simplification=4",
            ])
            .args([
                "--attribution",
                "FEMA, © OpenStreetMap contributors",
                "-n",
                "Overlays",
            ])
            .arg("-o")
            .arg(self.out("overlays", "pmtiles"));
        for (name, path) in &layers {
            cmd.arg("-L").arg(format!("{name}:{}", path.display()));
        }
        run(&mut cmd)
    }

    fn gazetteer(&self) -> anyhow::Result<()> {
        let b = self.cli.bbox;
        let path = self.out("gazetteer", "sqlite");
        let g = GazetteerWriter::create(&path)?;
        let mut n = 0u64;
        let mut err = None;
        for (file, polygon) in [("osm-points.geojsons", false), ("osm-areas.geojsons", true)] {
            osm::read_seq(&self.work(file), polygon, |f| {
                if b.contains(f.lon, f.lat) {
                    match g.add(&f.name, f.kind, f.lat, f.lon) {
                        Ok(()) => n += 1,
                        Err(e) => err = Some(e),
                    }
                }
            })?;
        }
        if let Some(e) = err {
            return Err(e);
        }
        let fema = self.work("fema-shelters.geojsons");
        if fema.is_file() {
            for line in std::fs::read_to_string(&fema)?.lines() {
                let v: Value = serde_json::from_str(line)?;
                let c = &v["geometry"]["coordinates"];
                if let (Some(lon), Some(lat), Some(name)) = (
                    c[0].as_f64(),
                    c[1].as_f64(),
                    v["properties"]["name"].as_str(),
                ) {
                    g.add(&format!("{name} (shelter site)"), "shelter", lat, lon)?;
                    n += 1;
                }
            }
        }
        g.set_meta("region", &self.cli.region)?;
        g.set_meta("name", &self.cli.name)?;
        g.set_meta("built", &chrono::Utc::now().format("%Y-%m-%d").to_string())?;
        g.set_meta(
            "source",
            "OpenStreetMap (ODbL), FEMA National Shelter System",
        )?;
        g.finish()?;
        self.note("gazetteer", format!("{n} places"))
    }

    /// `roads-<region>.bin`: highway ways from the clipped extract, split at
    /// junctions, with car and foot contraction hierarchies.
    fn roads(&self) -> anyhow::Result<()> {
        let pbf = self.work("region.osm.pbf");
        if !pbf.is_file() {
            bail!("{} is missing: run the clip step first", pbf.display());
        }
        let b = self.cli.bbox;
        let stats = roads::build_file(
            &pbf,
            &self.dir,
            [b.w, b.s, b.e, b.n],
            &self.out("roads", "bin"),
        )?;
        self.note("roads", roads::describe(&stats))
    }

    fn manifest(&self) -> anyhow::Result<()> {
        let mut sizes = BTreeMap::new();
        for (kind, ext) in [
            ("basemap", "pmtiles"),
            ("contours", "pmtiles"),
            ("hillshade", "pmtiles"),
            ("overlays", "pmtiles"),
            ("gazetteer", "sqlite"),
            ("roads", "bin"),
        ] {
            let p = self.out(kind, ext);
            if p.is_file() {
                sizes.insert(kind.to_string(), file_size(&p));
            }
        }
        let b = self.cli.bbox;
        let meta = json!({
            "name": self.cli.name,
            "built": chrono::Utc::now().format("%Y-%m-%d").to_string(),
            "bbox": [b.w, b.s, b.e, b.n],
            "max_zoom": self.cli.max_zoom,
            "attribution": [
                "© OpenStreetMap contributors",
                "USGS 3DEP (public domain)",
                "FEMA National Flood Hazard Layer and National Shelter System",
                "Natural Earth (public domain)"
            ],
            "size_bytes": sizes,
            "notes": self.notes(),
        });
        std::fs::write(
            self.out("region", "json"),
            serde_json::to_vec_pretty(&meta)?,
        )?;
        write_attribution(&self.cli.out)?;
        let total: u64 = sizes.values().sum();
        eprintln!("sizes (bytes): {sizes:?}, total {total}");
        Ok(())
    }
}

/// Percent-encode everything but unreserved characters.
fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let lower = w.to_lowercase();
            let mut c = lower.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

const ATTRIBUTION_MD: &str = "# Map data credits

The offline maps on this stick are built from these sources.

- Roads, road graph for directions, places, land cover, water, hospitals, pharmacies, fuel, police, fire stations, shelters, and water sources: © OpenStreetMap contributors. Available under the Open Database License (ODbL) 1.0, https://opendatacommons.org/licenses/odbl/1-0/ (full text in licenses/OpenStreetMap-ODbL-1.0.txt on this stick), see https://www.openstreetmap.org/copyright. The map tiles and place list are a Produced Work and derived database from OpenStreetMap data.
- Elevation, hillshade, and contour lines: U.S. Geological Survey 3D Elevation Program (3DEP), 1/3 arc-second DEM. Public domain.
- Flood zones: FEMA National Flood Hazard Layer (NFHL). Public domain. Flood zones are for reference only and can be out of date.
- Shelter sites: FEMA National Shelter System. Public domain. A listed site is not a sign that a shelter is open.
- Land outline: Natural Earth. Public domain.

Map software: MapLibre GL JS (BSD-3-Clause), PMTiles (BSD-3-Clause), Planetiler (Apache 2.0, used to build the tiles).

How these files were made: the topo pack is built with map-build from a Geofabrik OpenStreetMap extract cut to the pack's box with `osmium extract`. Map tiles are made with Planetiler, places and safety places are read with GDAL's OpenStreetMap driver (`ogr2ogr`), and the road graph uses `osmium tags-filter w/highway` and fast_paths. The source file and the box are listed under \"notes\" in maps/region-<id>.json.
";

/// The credits heading, shared by the regional and world sections.
const ATTRIBUTION_HEAD: &str = "# Map data credits

The offline maps on this stick are built from these sources.

";

/// `ATTRIBUTION.md` for the packs in `out`: the regional credits when a topo
/// regional pack is there, the world overview credits when it is, and each region
/// add-on's own section (its `credits_md`), in file name order.
fn attribution_md(out: &Path) -> anyhow::Result<String> {
    let mut regional = false;
    let mut world = None;
    let mut addons = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(out)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    files.sort();
    for path in files {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        if !(name.starts_with("region-") && name.ends_with(".json")) {
            continue;
        }
        let meta: Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        if name == format!("region-{}.json", world::REGION) {
            world = Some(meta);
        } else if let Some(c) = meta["credits_md"].as_str() {
            addons.push(c.trim_end().to_string());
        } else {
            regional = true;
        }
    }
    let mut md = if regional || (world.is_none() && addons.is_empty()) {
        ATTRIBUTION_MD.to_string()
    } else {
        ATTRIBUTION_HEAD.to_string()
    };
    let mut first = !regional;
    if let Some(meta) = world {
        if !first {
            md.push('\n');
        }
        md.push_str(&world::attribution_section(&meta));
        first = false;
    }
    for c in addons {
        if !first {
            md.push('\n');
        }
        md.push_str(&c);
        md.push('\n');
        first = false;
    }
    Ok(md)
}

fn write_attribution(out: &Path) -> anyhow::Result<()> {
    let md = attribution_md(out)?;
    let path = out.join("ATTRIBUTION.md");
    let part = path.with_extension("part");
    std::fs::write(&part, md)?;
    std::fs::rename(&part, &path)?;
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == "world") {
        let mut rest = vec![format!("{} world", args[0])];
        rest.extend(args.into_iter().skip(2));
        return world::main(rest);
    }
    if args.get(1).is_some_and(|a| a == "extract-region") {
        let mut rest = vec![format!("{} extract-region", args[0])];
        rest.extend(args.into_iter().skip(2));
        return addon::main(rest);
    }
    let cli = Cli::parse();
    if cli.region.is_empty()
        || !cli
            .region
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        bail!("--region must be lowercase letters, digits, and hyphens");
    }
    let dir = cli.work.join(&cli.region);
    let downloads = cli.work.join("downloads");
    std::fs::create_dir_all(&dir)?;
    std::fs::create_dir_all(&downloads)?;
    std::fs::create_dir_all(&cli.out)?;
    let steps: Vec<Step> = if cli.steps.is_empty() {
        ALL.to_vec()
    } else {
        let mut s = cli.steps.clone();
        s.sort();
        s.dedup();
        s
    };
    let ctx = Ctx {
        cli,
        dir,
        downloads,
    };
    for step in steps {
        eprintln!("== {step:?}");
        let started = std::time::Instant::now();
        match step {
            Step::Clip => ctx.clip(),
            Step::Basemap => ctx.basemap(),
            Step::Dem => ctx.dem(),
            Step::Contours => ctx.contours(),
            Step::Terrain => ctx.terrain(),
            Step::Osm => ctx.osm(),
            Step::Overlays => ctx.overlays(),
            Step::Gazetteer => ctx.gazetteer(),
            Step::Roads => ctx.roads(),
            Step::Manifest => ctx.manifest(),
        }
        .with_context(|| format!("step {step:?}"))?;
        eprintln!("   {step:?} took {:.1}s", started.elapsed().as_secs_f64());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bbox_parsing() {
        let b = parse_bbox("-82.95,35.38,-82.2,35.88").unwrap();
        assert_eq!((b.w, b.n), (-82.95, 35.88));
        assert!(parse_bbox("1,2,3").is_err());
        assert!(parse_bbox("10,0,5,1").is_err());
        assert!(b.contains(-82.5, 35.6));
        assert!(!b.contains(-83.5, 35.6));
    }

    #[test]
    fn attribution_lists_regional_and_world_credits() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        // Regional only: the same text as before the world map.
        std::fs::write(d.join("region-buncombe-nc.json"), "{}").unwrap();
        assert_eq!(attribution_md(d).unwrap(), ATTRIBUTION_MD);
        std::fs::write(
            d.join("region-world.json"),
            r#"{"max_zoom":8,"sources":{"protomaps":{"build":"20261115"}}}"#,
        )
        .unwrap();
        let md = attribution_md(d).unwrap();
        assert!(md.starts_with(ATTRIBUTION_MD));
        assert!(md.contains("## World overview") && md.contains("GeoNames"));
        // World only: no regional sources listed.
        std::fs::remove_file(d.join("region-buncombe-nc.json")).unwrap();
        let md = attribution_md(d).unwrap();
        assert!(md.starts_with(ATTRIBUTION_HEAD) && !md.contains("USGS"));
        write_attribution(d).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("ATTRIBUTION.md")).unwrap(),
            md
        );
    }

    #[test]
    fn attribution_adds_region_addon_sections() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        std::fs::write(
            d.join("region-us-nc.json"),
            r###"{"schema":"protomaps","credits_md":"## Region add-on: North Carolina\n\n- Tiles.\n"}"###,
        )
        .unwrap();
        // Add-on only: the heading and its section, no topo sources.
        let md = attribution_md(d).unwrap();
        assert_eq!(
            md,
            format!("{ATTRIBUTION_HEAD}## Region add-on: North Carolina\n\n- Tiles.\n")
        );
        std::fs::write(
            d.join("region-world.json"),
            r#"{"max_zoom":8,"sources":{"protomaps":{"build":"20261115"}}}"#,
        )
        .unwrap();
        std::fs::write(d.join("region-buncombe-nc.json"), "{}").unwrap();
        let md = attribution_md(d).unwrap();
        assert!(md.starts_with(ATTRIBUTION_MD));
        let world = md.find("## World overview").unwrap();
        let addon = md.find("## Region add-on: North Carolina").unwrap();
        assert!(world < addon && md.ends_with("- Tiles.\n"));
    }

    #[test]
    fn title_case_names() {
        assert_eq!(
            title_case("CANDLER ELEMENTARY  SCHOOL"),
            "Candler Elementary School"
        );
    }
}
