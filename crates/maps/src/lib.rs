//! Offline maps: region packs in `maps/`, place search, pins, and the `find_place`
//! model tool. See `docs/maps.md`.
//!
//! A region pack is a set of files sharing a region id:
//!
//! - `basemap-<region>.pmtiles`: OSM vector tiles (Planetiler, max zoom 13)
//! - `contours-<region>.pmtiles`: 40 ft / 200 ft contour lines (vector)
//! - `hillshade-<region>.pmtiles`: Terrain-RGB elevation (raster), for hillshading
//!   and elevation under the cursor
//! - `overlays-<region>.pmtiles`: flood zones, shelters, hospitals, water (vector)
//! - `gazetteer-<region>.sqlite`: place names (FTS5)
//! - `roads-<region>.bin`: road graph for offline directions (optional, see [`roads`])
//! - `region-<region>.json`: display name, build date, sources (optional)
//!
//! `ATTRIBUTION.md` in the folder lists data credits.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

pub mod gazetteer;
pub mod pins;
pub mod pmtiles;
pub mod roads;
pub mod tools;

pub use gazetteer::{Gazetteer, GazetteerWriter, Place};
pub use pins::{Here, Pin, PinFile, PinInput};
pub use roads::{Profile, RoadGraph, Route, RouteError};
pub use tools::{RouteLink, ShowPlace};

/// Layer kinds, in drawing order.
pub const LAYER_KINDS: &[&str] = &["basemap", "hillshade", "contours", "overlays"];

/// Always shown on the map.
pub const OSM_ATTRIBUTION: &str = "© OpenStreetMap contributors";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Layer {
    /// `basemap`, `hillshade`, `contours`, `overlays`, or another name from the file.
    pub kind: String,
    pub file: String,
    /// Where the UI reads it: `/maps/<file>`.
    pub url: String,
    pub size_bytes: u64,
    pub min_zoom: u8,
    pub max_zoom: u8,
    pub tile_type: &'static str,
    pub bounds: [f64; 4],
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GazetteerInfo {
    pub file: String,
    pub size_bytes: u64,
    pub place_count: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RoadsInfo {
    pub file: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegionPack {
    pub id: String,
    pub name: String,
    pub built: Option<String>,
    /// Union of the layers' bounds: `[west, south, east, north]`.
    pub bounds: Option<[f64; 4]>,
    pub center: Option<[f64; 2]>,
    pub layers: Vec<Layer>,
    pub gazetteer: Option<GazetteerInfo>,
    /// Road graph for directions, when the pack has one.
    pub roads: Option<RoadsInfo>,
    pub size_bytes: u64,
    pub attribution: Vec<String>,
}

/// `region-<id>.json`, written by `tools/map-build`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct RegionMeta {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub built: Option<String>,
    #[serde(default)]
    pub attribution: Vec<String>,
}

pub struct Maps {
    dir: PathBuf,
    regions: Vec<RegionPack>,
    gazetteers: Vec<Gazetteer>,
    roads: Vec<RoadsSlot>,
    /// Files that could not be read, as `file: reason`.
    pub problems: Vec<String>,
}

/// A road graph file, loaded on the first route request (it takes RAM).
struct RoadsSlot {
    region: String,
    path: PathBuf,
    graph: OnceLock<Result<Arc<RoadGraph>, String>>,
}

/// Why a route could not be made.
#[derive(Debug, Clone, PartialEq)]
pub enum RouteFailure {
    /// No region with a road graph holds both points.
    NoRoads,
    /// The graph file could not be read.
    Load(String),
    Route(RouteError),
}

impl std::fmt::Display for RouteFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoRoads => {
                f.write_str("The offline road map on this stick does not cover both points.")
            }
            Self::Load(e) => write!(f, "The road map could not be read: {e}"),
            Self::Route(e) => write!(f, "{e}"),
        }
    }
}

/// How far (degrees) past a region's bounds a route end may sit.
const ROUTE_MARGIN_DEG: f64 = 0.02;

fn region<'a>(regions: &'a mut BTreeMap<String, RegionPack>, id: &str) -> &'a mut RegionPack {
    regions.entry(id.to_string()).or_insert_with(|| RegionPack {
        id: id.to_string(),
        name: id.to_string(),
        built: None,
        bounds: None,
        center: None,
        layers: Vec::new(),
        gazetteer: None,
        roads: None,
        size_bytes: 0,
        attribution: vec![OSM_ATTRIBUTION.to_string()],
    })
}

/// Split `basemap-western-nc.pmtiles` into (`basemap`, `western-nc`).
fn split_name(stem: &str) -> Option<(&str, &str)> {
    let (kind, region) = stem.split_once('-')?;
    (!kind.is_empty() && !region.is_empty()).then_some((kind, region))
}

/// File names the server may hand out: plain names, no paths, `.pmtiles` only.
pub fn is_safe_tile_name(name: &str) -> bool {
    name.ends_with(".pmtiles")
        && name.len() <= 200
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

impl Maps {
    /// An empty set of maps (no folder).
    pub fn empty(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
            regions: Vec::new(),
            gazetteers: Vec::new(),
            roads: Vec::new(),
            problems: Vec::new(),
        }
    }

    /// Scan `dir` (normally `StickPaths::maps()`). A missing folder gives no regions.
    pub fn open(dir: &Path) -> anyhow::Result<Self> {
        let mut maps = Self::empty(dir);
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(maps),
            Err(e) => return Err(e.into()),
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        files.sort();

        let mut regions: BTreeMap<String, RegionPack> = BTreeMap::new();
        for path in &files {
            let Some(file) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if file.starts_with('.') {
                continue;
            }
            let size = path.metadata().map(|m| m.len()).unwrap_or(0);
            let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
            let Some((kind, id)) = split_name(stem) else {
                continue;
            };
            match (ext, kind) {
                ("pmtiles", _) if is_safe_tile_name(file) => match pmtiles::read_header(path) {
                    Ok(h) => {
                        let r = region(&mut regions, id);
                        r.size_bytes += size;
                        r.layers.push(Layer {
                            kind: kind.to_string(),
                            file: file.to_string(),
                            url: format!("/maps/{file}"),
                            size_bytes: size,
                            min_zoom: h.min_zoom,
                            max_zoom: h.max_zoom,
                            tile_type: h.tile_type,
                            bounds: h.bounds,
                        });
                    }
                    Err(e) => maps.problems.push(format!("{file}: {e}")),
                },
                ("bin", "roads") => match roads::check_header(path) {
                    Ok(()) => {
                        let r = region(&mut regions, id);
                        r.size_bytes += size;
                        r.roads = Some(RoadsInfo {
                            file: file.to_string(),
                            size_bytes: size,
                        });
                        maps.roads.push(RoadsSlot {
                            region: id.to_string(),
                            path: path.clone(),
                            graph: OnceLock::new(),
                        });
                    }
                    Err(e) => maps.problems.push(format!("{file}: {e}")),
                },
                ("sqlite", "gazetteer") => match Gazetteer::open(path, id) {
                    Ok(g) => {
                        let count = g.place_count().unwrap_or(0);
                        let r = region(&mut regions, id);
                        r.size_bytes += size;
                        r.gazetteer = Some(GazetteerInfo {
                            file: file.to_string(),
                            size_bytes: size,
                            place_count: count,
                        });
                        maps.gazetteers.push(g);
                    }
                    Err(e) => maps.problems.push(format!("{file}: {e}")),
                },
                ("json", "region") => {
                    match std::fs::read(path)
                        .map_err(anyhow::Error::from)
                        .and_then(|b| Ok(serde_json::from_slice::<RegionMeta>(&b)?))
                    {
                        Ok(meta) => {
                            let r = region(&mut regions, id);
                            if let Some(n) = meta.name.filter(|n| !n.trim().is_empty()) {
                                r.name = n;
                            }
                            r.built = meta.built;
                            for a in meta.attribution {
                                if !r.attribution.contains(&a) {
                                    r.attribution.push(a);
                                }
                            }
                        }
                        Err(e) => maps.problems.push(format!("{file}: {e}")),
                    }
                }
                _ => {}
            }
        }
        for r in regions.values_mut() {
            r.layers.sort_by_key(|l| {
                LAYER_KINDS
                    .iter()
                    .position(|k| *k == l.kind)
                    .unwrap_or(LAYER_KINDS.len())
            });
            r.bounds = r
                .layers
                .iter()
                .map(|l| l.bounds)
                .filter(|b| b[0] < b[2] && b[1] < b[3])
                .reduce(|a, b| {
                    [
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].max(b[2]),
                        a[3].max(b[3]),
                    ]
                });
            r.center = r.bounds.map(|b| [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
        }
        maps.regions = regions.into_values().collect();
        Ok(maps)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn regions(&self) -> &[RegionPack] {
        &self.regions
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// True when place search (and the `find_place` tool) can work.
    /// True when directions can work (some region has a road graph).
    pub fn has_roads(&self) -> bool {
        !self.roads.is_empty()
    }

    /// The road graph of a region, loaded on first use.
    pub fn road_graph(&self, region: &str) -> Option<Result<Arc<RoadGraph>, String>> {
        let slot = self.roads.iter().find(|s| s.region == region)?;
        Some(
            slot.graph
                .get_or_init(|| {
                    RoadGraph::open(&slot.path)
                        .map(Arc::new)
                        .map_err(|e| format!("{e:#}"))
                })
                .clone(),
        )
    }

    /// Route between two (lat, lon) points in the first region whose road graph
    /// covers both. Returns the region id with the route.
    pub fn route(
        &self,
        from: (f64, f64),
        to: (f64, f64),
        profile: Profile,
    ) -> Result<(String, Route), RouteFailure> {
        let inside = |b: [f64; 4], (lat, lon): (f64, f64)| {
            lon >= b[0] - ROUTE_MARGIN_DEG
                && lat >= b[1] - ROUTE_MARGIN_DEG
                && lon <= b[2] + ROUTE_MARGIN_DEG
                && lat <= b[3] + ROUTE_MARGIN_DEG
        };
        let mut last = RouteFailure::NoRoads;
        for slot in &self.roads {
            let graph = match self.road_graph(&slot.region) {
                Some(Ok(g)) => g,
                Some(Err(e)) => {
                    last = RouteFailure::Load(e);
                    continue;
                }
                None => continue,
            };
            if !(inside(graph.bounds, from) && inside(graph.bounds, to)) {
                continue;
            }
            match graph.route(from, to, profile) {
                Ok(r) => return Ok((slot.region.clone(), r)),
                Err(e) => last = RouteFailure::Route(e),
            }
        }
        Err(last)
    }

    pub fn has_gazetteer(&self) -> bool {
        !self.gazetteers.is_empty()
    }

    /// Path of a listed `.pmtiles` file, or `None` for anything else.
    pub fn tile_path(&self, file: &str) -> Option<PathBuf> {
        if !is_safe_tile_name(file) {
            return None;
        }
        self.regions
            .iter()
            .flat_map(|r| &r.layers)
            .any(|l| l.file == file)
            .then(|| self.dir.join(file))
    }

    /// `ATTRIBUTION.md` from the maps folder, or an empty string.
    pub fn attribution_md(&self) -> String {
        std::fs::read_to_string(self.dir.join("ATTRIBUTION.md")).unwrap_or_default()
    }

    /// FTS candidates across every region's gazetteer, unranked.
    pub fn candidates(&self, query: &str) -> anyhow::Result<Vec<(Place, f64)>> {
        let mut out = Vec::new();
        for g in &self.gazetteers {
            out.extend(g.candidates(query)?);
        }
        Ok(out)
    }

    /// Place search for the UI: best matches first.
    pub fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Place>> {
        Ok(gazetteer::rank(query, self.candidates(query)?, limit))
    }

    /// Place search sorted by distance from a point (for "near the map centre").
    pub fn search_near(
        &self,
        query: &str,
        lat: f64,
        lon: f64,
        limit: usize,
    ) -> anyhow::Result<Vec<(Place, f64)>> {
        let mut v: Vec<(Place, f64)> = gazetteer::rank(query, self.candidates(query)?, usize::MAX)
            .into_iter()
            .map(|p| {
                let d = gazetteer::distance_km(lat, lon, p.lat, p.lon);
                (p, d)
            })
            .collect();
        v.sort_by(|a, b| a.1.total_cmp(&b.1));
        v.truncate(limit);
        Ok(v)
    }

    /// Places of the given kinds (any kind when empty) nearest to a point, across
    /// every region, closest first, with distance and direction from the point.
    pub fn nearest(
        &self,
        lat: f64,
        lon: f64,
        kinds: &[&str],
        limit: usize,
    ) -> anyhow::Result<Vec<NearPlace>> {
        let mut all = Vec::new();
        for g in &self.gazetteers {
            // A few extra: the same place mapped as a node and an area is one place.
            all.extend(g.nearest(lat, lon, kinds, limit * 2 + 2)?);
        }
        let mut v: Vec<NearPlace> = all
            .into_iter()
            .map(|p| NearPlace::from_point(p, lat, lon))
            .collect();
        v.sort_by(|a, b| a.distance_km.total_cmp(&b.distance_km));
        let mut seen = std::collections::HashSet::new();
        v.retain(|p| seen.insert((p.name.to_lowercase(), p.kind.clone())));
        v.truncate(limit);
        Ok(v)
    }

    /// What the map knows near a point, for "Ask about this spot": the closest
    /// places of any kind and the nearest settlement and safety places.
    pub fn spot(&self, lat: f64, lon: f64) -> anyhow::Result<Spot> {
        let region = self
            .regions
            .iter()
            .find(|r| {
                r.bounds
                    .is_some_and(|b| lon >= b[0] && lat >= b[1] && lon <= b[2] && lat <= b[3])
            })
            .map(|r| r.name.clone());
        // Far outside every region: no list of places hundreds of km away.
        let bounds: Vec<[f64; 4]> = self.regions.iter().filter_map(|r| r.bounds).collect();
        let m = SPOT_OUTSIDE_MARGIN_DEG;
        if !bounds.is_empty()
            && !bounds
                .iter()
                .any(|b| lon >= b[0] - m && lat >= b[1] - m && lon <= b[2] + m && lat <= b[3] + m)
        {
            return Ok(Spot {
                lat,
                lon,
                region: None,
                outside_region: true,
                nearby: Vec::new(),
                nearest: BTreeMap::new(),
            });
        }
        let mut nearby = self.nearest(lat, lon, &[], SPOT_NEARBY)?;
        nearby.retain(|p| p.distance_km <= SPOT_NEARBY_KM);
        let mut nearest = BTreeMap::new();
        for (key, kinds) in SPOT_KINDS {
            if let Some(p) = self.nearest(lat, lon, kinds, 1)?.into_iter().next() {
                nearest.insert(*key, p);
            }
        }
        Ok(Spot {
            lat,
            lon,
            region,
            outside_region: false,
            nearby,
            nearest,
        })
    }
}

/// A spot this far (degrees, about 10 km) or more outside every region's bounds is
/// outside the map: [`Maps::spot`] lists no places for it.
pub const SPOT_OUTSIDE_MARGIN_DEG: f64 = 0.1;

/// Closest places of any kind listed for a spot.
pub const SPOT_NEARBY: usize = 6;
/// Only places this close count as "nearby".
pub const SPOT_NEARBY_KM: f64 = 8.0;
/// Nearest place of each of these groups is listed for a spot.
pub const SPOT_KINDS: &[(&str, &[&str])] = &[
    (
        "settlement",
        &[
            "city",
            "town",
            "village",
            "hamlet",
            "suburb",
            "neighbourhood",
        ],
    ),
    ("hospital", &["hospital"]),
    ("shelter", &["shelter"]),
    ("drinking_water", &["drinking_water"]),
    ("fire_station", &["fire_station"]),
    ("police", &["police"]),
    ("pharmacy", &["pharmacy"]),
];

/// A place with its straight-line distance and direction from a point.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NearPlace {
    pub name: String,
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    pub distance_km: f64,
    /// Compass direction from the point to the place: "north", "southwest", ...
    pub direction: &'static str,
}

impl NearPlace {
    fn from_point(p: Place, lat: f64, lon: f64) -> Self {
        let d = gazetteer::distance_km(lat, lon, p.lat, p.lon);
        let direction = gazetteer::compass(gazetteer::bearing_deg(lat, lon, p.lat, p.lon));
        Self {
            name: p.name,
            kind: p.kind,
            lat: p.lat,
            lon: p.lon,
            distance_km: (d * 100.0).round() / 100.0,
            direction,
        }
    }
}

/// `GET /api/maps/spot`: map facts near a point.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Spot {
    pub lat: f64,
    pub lon: f64,
    /// The region whose bounds hold the point, if any.
    pub region: Option<String>,
    /// The point is outside every region (by [`SPOT_OUTSIDE_MARGIN_DEG`]); `nearby`
    /// and `nearest` are then empty.
    pub outside_region: bool,
    pub nearby: Vec<NearPlace>,
    /// Keys from [`SPOT_KINDS`]; a group with no place on the map is left out.
    pub nearest: BTreeMap<&'static str, NearPlace>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny region: a few towns and POIs around Asheville, NC.
    pub(crate) fn fixture() -> (tempfile::TempDir, Maps) {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let g = GazetteerWriter::create(&d.join("gazetteer-test.sqlite")).unwrap();
        for (name, kind, lat, lon) in [
            ("Asheville", "city", 35.5951, -82.5515),
            ("Weaverville", "town", 35.6970, -82.5607),
            ("Black Mountain", "town", 35.6179, -82.3212),
            ("Mount Mitchell", "peak", 35.7650, -82.2652),
            ("Mission Hospital", "hospital", 35.5776, -82.5490),
            ("Mission Hospital", "hospital", 35.5778, -82.5492),
            (
                "Charles George VA Medical Center",
                "hospital",
                35.5806,
                -82.4794,
            ),
            ("Weaverville Pharmacy", "pharmacy", 35.6960, -82.5600),
            ("Lake Julian", "water", 35.4806, -82.5381),
            (
                "Mount Mitchell State Park Spring",
                "spring",
                35.7600,
                -82.2700,
            ),
        ] {
            g.add(name, kind, lat, lon).unwrap();
        }
        g.set_meta("region", "test").unwrap();
        g.finish().unwrap();
        std::fs::write(
            d.join("basemap-test.pmtiles"),
            pmtiles::fake_header(1, 0, 13, [-82.9, 35.4, -82.2, 35.9]),
        )
        .unwrap();
        std::fs::write(
            d.join("hillshade-test.pmtiles"),
            pmtiles::fake_header(2, 0, 13, [-83.0, 35.3, -82.1, 35.95]),
        )
        .unwrap();
        std::fs::write(d.join("contours-bad.pmtiles"), b"nope").unwrap();
        std::fs::write(
            d.join("region-test.json"),
            r#"{"name":"Test County","built":"2026-11-05","attribution":["USGS 3DEP (public domain)"]}"#,
        )
        .unwrap();
        std::fs::write(d.join("notes.txt"), "ignored").unwrap();
        let maps = Maps::open(d).unwrap();
        (dir, maps)
    }

    #[test]
    fn lists_regions_and_layers() {
        let (_d, maps) = fixture();
        assert_eq!(maps.regions().len(), 1);
        let r = &maps.regions()[0];
        assert_eq!(r.id, "test");
        assert_eq!(r.name, "Test County");
        let kinds: Vec<_> = r.layers.iter().map(|l| l.kind.as_str()).collect();
        assert_eq!(kinds, ["basemap", "hillshade"]);
        assert_eq!(r.layers[0].url, "/maps/basemap-test.pmtiles");
        assert_eq!(r.layers[1].tile_type, "png");
        assert_eq!(r.gazetteer.as_ref().unwrap().place_count, 10);
        assert_eq!(r.attribution[0], OSM_ATTRIBUTION);
        assert!(r.attribution.iter().any(|a| a.contains("USGS")));
        let b = r.bounds.unwrap();
        assert!((b[0] + 83.0).abs() < 1e-6 && (b[3] - 35.95).abs() < 1e-6);
        assert_eq!(maps.problems.len(), 1, "{:?}", maps.problems);
        assert!(maps.has_gazetteer());
    }

    #[test]
    fn tile_path_only_serves_listed_pmtiles() {
        let (d, maps) = fixture();
        assert_eq!(
            maps.tile_path("basemap-test.pmtiles"),
            Some(d.path().join("basemap-test.pmtiles"))
        );
        for bad in [
            "contours-bad.pmtiles",
            "gazetteer-test.sqlite",
            "../basemap-test.pmtiles",
            "x/basemap-test.pmtiles",
            "missing-test.pmtiles",
            ".basemap-test.pmtiles",
        ] {
            assert_eq!(maps.tile_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn search_ranks_exact_names_and_dedupes() {
        let (_d, maps) = fixture();
        let hits = maps.search("weaverville", 5).unwrap();
        assert_eq!(hits[0].name, "Weaverville");
        assert_eq!(hits[1].name, "Weaverville Pharmacy");
        let hits = maps.search("mission hosp", 5).unwrap();
        assert_eq!(hits.len(), 1, "node and area are one place: {hits:?}");
        // Kind words.
        let hits = maps.search("hospital", 5).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits.iter().all(|h| h.kind == "hospital"));
        let hits = maps.search("gas station drugstore", 5).unwrap();
        assert_eq!(hits[0].kind, "pharmacy");
        assert!(maps.search("\"NEAR(", 5).unwrap().is_empty());
        assert!(maps.search("zzzz", 5).unwrap().is_empty());
    }

    #[test]
    fn spot_lists_nearest_places_and_safety_places() {
        let (_d, maps) = fixture();
        // Just north of downtown Asheville.
        let s = maps.spot(35.60, -82.551).unwrap();
        assert_eq!(s.region.as_deref(), Some("Test County"));
        assert_eq!(s.nearby[0].name, "Asheville");
        assert!(s.nearby[0].distance_km < 1.0);
        assert!(s.nearby.iter().all(|p| p.distance_km <= SPOT_NEARBY_KM));
        // The node and the area of Mission Hospital are one place.
        assert_eq!(
            s.nearby
                .iter()
                .filter(|p| p.name == "Mission Hospital")
                .count(),
            1
        );
        let h = &s.nearest["hospital"];
        assert_eq!(h.name, "Mission Hospital");
        assert_eq!(h.direction, "south");
        assert_eq!(s.nearest["settlement"].name, "Asheville");
        assert_eq!(s.nearest["pharmacy"].name, "Weaverville Pharmacy");
        assert!(!s.nearest.contains_key("shelter"));
        assert!(!s.outside_region);
        // Just past the edge (bounds end at 35.95): no region, places still listed.
        let edge = maps.spot(36.0, -82.5).unwrap();
        assert!(edge.region.is_none() && !edge.outside_region);
        assert_eq!(edge.nearest["settlement"].name, "Weaverville");
        // Far outside every region: said so, and no places hundreds of km away.
        for (lat, lon) in [(36.5, -82.5), (40.7, -74.0), (-33.9, 151.2)] {
            let far = maps.spot(lat, lon).unwrap();
            assert!(far.outside_region, "{lat},{lon}");
            assert!(far.region.is_none() && far.nearby.is_empty() && far.nearest.is_empty());
        }
    }

    #[test]
    fn routes_through_the_region_road_graph() {
        let (d, maps) = fixture();
        assert!(!maps.has_roads());
        assert_eq!(
            maps.route((35.6, -82.55), (35.61, -82.53), Profile::Car),
            Err(RouteFailure::NoRoads)
        );
        std::fs::write(d.path().join("roads-test.bin"), roads::tests::town_bytes()).unwrap();
        std::fs::write(d.path().join("roads-broken.bin"), b"PSROADS1 not gzip").unwrap();
        std::fs::write(d.path().join("roads-junk.bin"), b"junk").unwrap();
        let maps = Maps::open(d.path()).unwrap();
        assert!(maps.has_roads());
        let r = maps.regions().iter().find(|r| r.id == "test").unwrap();
        assert_eq!(r.roads.as_ref().unwrap().file, "roads-test.bin");
        assert!(
            maps.problems
                .iter()
                .any(|p| p.starts_with("roads-junk.bin"))
        );
        let (region, route) = maps
            .route((35.6002, -82.5501), (35.61, -82.531), Profile::Car)
            .unwrap();
        assert_eq!(region, "test");
        assert!(route.distance_m > 2000.0);
        // Loaded once, then reused.
        let g1 = maps.road_graph("test").unwrap().unwrap();
        let g2 = maps.road_graph("test").unwrap().unwrap();
        assert!(Arc::ptr_eq(&g1, &g2));
        // A damaged file is reported when used; another region still routes.
        assert!(maps.road_graph("broken").unwrap().is_err());
        // Outside every graph.
        assert_eq!(
            maps.route((40.0, -80.0), (35.61, -82.531), Profile::Foot),
            Err(RouteFailure::Load(
                maps.road_graph("broken").unwrap().unwrap_err()
            ))
        );
        assert!(maps.road_graph("nope").is_none());
    }

    #[test]
    fn get_directions_routes_to_the_nearest_match() {
        let (d, _) = fixture();
        std::fs::write(d.path().join("roads-test.bin"), roads::tests::town_bytes()).unwrap();
        let maps = Maps::open(d.path()).unwrap();
        let here = Some((35.6002, -82.5501));
        let out = tools::directions(&maps, r#"{"to":"nearest hospital"}"#, here);
        assert!(
            out.content.starts_with("Route by car from the user's"),
            "{}",
            out.content
        );
        assert!(out.content.contains("Mission Hospital"), "{}", out.content);
        assert!(out.content.contains("Steps:\n1. Head"), "{}", out.content);
        assert!(out.content.contains(roads::NOTICE));
        let show = out.show.unwrap();
        assert_eq!(show.name, "Mission Hospital");
        let link = show.route.unwrap();
        assert_eq!(link.from, [35.6002, -82.5501]);
        assert_eq!(link.from_name, "I’m here");
        assert_eq!(link.profile, Profile::Car);
        assert!(link.distance_m > 0.0 && link.time_s > 0.0);
        // On foot, from a named start.
        let out = tools::directions(
            &maps,
            r#"{"to":"Mission Hospital","from":"Asheville","profile":"foot"}"#,
            None,
        );
        assert!(
            out.content.starts_with("Route on foot from Asheville"),
            "{}",
            out.content
        );
        // No start at all: ask, do not guess.
        let out = tools::directions(&maps, r#"{"to":"hospital"}"#, None);
        assert!(out.content.starts_with("No start point"), "{}", out.content);
        assert!(out.show.is_none());
        let out = tools::directions(&maps, r#"{"to":"hospital","from":"me"}"#, None);
        assert!(out.content.starts_with("No start point"));
        let out = tools::directions(&maps, r#"{"to":"hospital","from":"Atlantis"}"#, None);
        assert!(
            out.content.contains("not on the offline map"),
            "{}",
            out.content
        );
        let out = tools::directions(&maps, r#"{"to":"volcano"}"#, here);
        assert!(out.content.starts_with("No places"));
        // Too far from the road graph: straight-line distance only.
        let out = tools::directions(
            &maps,
            r#"{"to":"Mission Hospital","from":"Black Mountain"}"#,
            None,
        );
        assert!(
            out.content.starts_with("No route by road"),
            "{}",
            out.content
        );
        assert!(out.show.unwrap().route.is_none());
        let out = tools::directions(&maps, "{}", here);
        assert!(out.content.starts_with("Error"));
        assert!(tools::is_map_tool("get_directions"));
        assert!(tools::is_directions_tool("get-directions"));
        assert_eq!(
            tools::tool_label("get_directions", r#"{"to":"hospital"}"#),
            "Finding a route to “hospital”"
        );
        assert_eq!(
            tools::tool_label("find_place", r#"{"query":"hospital"}"#),
            "Finding “hospital” on the map"
        );
        let prompt = tools::system_prompt(&maps);
        assert!(prompt.contains("call get_directions"), "{prompt}");
        assert!(prompt.contains("closed or damaged"));
    }

    #[test]
    fn missing_folder_is_empty() {
        let maps = Maps::open(Path::new("/no/such/folder")).unwrap();
        assert!(maps.is_empty() && !maps.has_gazetteer());
    }

    #[test]
    fn find_place_sorts_by_distance_from_near() {
        let (_d, maps) = fixture();
        let out = tools::execute(&maps, r#"{"query":"hospital","near":"Weaverville"}"#, None);
        assert!(
            out.content.contains("nearest to Weaverville"),
            "{}",
            out.content
        );
        let show = out.show.unwrap();
        assert_eq!(show.name, "Mission Hospital");
        assert_eq!(show.kind, "hospital");
        // From Black Mountain the VA center is closer.
        let out = tools::execute(
            &maps,
            r#"{"query":"nearest hospital near Black Mountain"}"#,
            None,
        );
        assert_eq!(out.show.unwrap().name, "Charles George VA Medical Center");
        assert!(out.content.contains("km"));
        assert!(out.content.contains("straight-line"));
    }

    #[test]
    fn find_place_uses_here_and_handles_misses() {
        let (_d, maps) = fixture();
        let out = tools::execute(&maps, r#"{"query":"spring"}"#, Some((35.76, -82.27)));
        assert!(out.content.contains("marked spot"), "{}", out.content);
        assert_eq!(out.show.unwrap().kind, "spring");
        let out = tools::execute(&maps, r#"{"query":"volcano"}"#, None);
        assert!(out.show.is_none());
        assert!(out.content.contains("No places"));
        let out = tools::execute(&maps, r#"{"query":"hospital","near":"Atlantis"}"#, None);
        assert!(out.content.contains("not on the map"), "{}", out.content);
        assert!(out.show.is_some());
        let out = tools::execute(&maps, "not json at all", None);
        assert!(out.content.contains("No places") || out.show.is_some());
        let out = tools::execute(&maps, "{}", None);
        assert!(out.content.starts_with("Error"));
        assert!(tools::is_map_tool("find-place"));
        assert_eq!(
            tools::label(r#"{"query":"hospital","near":"Weaverville"}"#),
            "Finding “hospital” near Weaverville on the map"
        );
        let defs = tools::definitions(false);
        assert_eq!(defs[0]["function"]["name"], "find_place");
        assert_eq!(defs.as_array().unwrap().len(), 1);
        assert_eq!(
            tools::definitions(true)[1]["function"]["name"],
            "get_directions"
        );
        // Spot questions are answered only from the facts given.
        let prompt = tools::system_prompt(&maps);
        assert!(prompt.contains("Map facts for this spot"), "{prompt}");
        assert!(prompt.contains("answer only from those facts and the library"));
    }
}
