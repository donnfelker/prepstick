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
//!
//! The world overview (`region-world.json` with `"overview": true`) is a pack like
//! the others, built from a Protomaps planet build (`"schema": "protomaps"`) to z8
//! with a GeoNames gazetteer. It is not a detailed region: place search lists its
//! matches after the regional ones, and "Ask about this spot" and directions say
//! when a point is outside every detailed region ([`WORLD_ONLY_NOTICE`]).
//!
//! Region add-ons (`map-build extract-region`) are detailed regions in the same
//! Protomaps schema, cut from the same build to z15, with a GeoNames gazetteer and,
//! for US states, a road graph. Their `region-<id>.json` lists the boxes the region
//! covers (`boxes`), so a region made of several boxes (Nordic countries with
//! Iceland) does not claim the sea between them, and carries its credits
//! (`credits_md`), which [`Maps::attribution_md`] adds to `ATTRIBUTION.md`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

pub mod gazetteer;
pub mod pins;
pub mod pmtiles;
pub mod roads;
pub mod tools;

#[cfg(test)]
mod scale_tests;

pub use gazetteer::{Gazetteer, GazetteerWriter, Place};
pub use pins::{Here, Pin, PinFile, PinInput};
pub use roads::{Profile, RoadGraph, Route, RouteError};
pub use tools::{RouteLink, ShowPlace};

/// Layer kinds, in drawing order.
pub const LAYER_KINDS: &[&str] = &["basemap", "hillshade", "contours", "overlays"];

/// Always shown on the map.
pub const OSM_ATTRIBUTION: &str = "© OpenStreetMap contributors";

/// Tile schema of the packs `tools/map-build` makes from OSM with Planetiler.
pub const SCHEMA_PREPSTICK: &str = "prepstick";
/// Tile schema of packs cut from a Protomaps basemap build (the world overview).
pub const SCHEMA_PROTOMAPS: &str = "protomaps";

/// Said for a point outside every detailed region when the world overview covers it.
pub const WORLD_ONLY_NOTICE: &str =
    "No detailed map here. The world map shows towns and main roads only.";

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
    /// Tile schema: [`SCHEMA_PREPSTICK`] (the default) or [`SCHEMA_PROTOMAPS`].
    pub schema: String,
    /// The world overview: drawn under the detailed regions, searched after them.
    pub overview: bool,
    /// The boxes the region covers, `[west, south, east, north]` each, from
    /// `region-<id>.json`. Empty: the region covers its `bounds`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub boxes: Vec<[f64; 4]>,
    /// Credits section for `ATTRIBUTION.md`, from `region-<id>.json`.
    #[serde(skip)]
    pub credits_md: Option<String>,
    /// The gazetteer has the safety places (hospitals, pharmacies, shelters...)
    /// from OpenStreetMap. False for an add-on built without an OSM extract: its
    /// place list then has few of them. Listed only when false.
    #[serde(skip_serializing_if = "is_true")]
    pub safety_pois: bool,
}

fn is_true(b: &bool) -> bool {
    *b
}

impl RegionPack {
    /// Is the point within `margin` degrees of the area this region covers (its
    /// boxes when it lists them, else its bounds)?
    pub fn covers(&self, lat: f64, lon: f64, margin: f64) -> bool {
        let inside = |b: &[f64; 4]| {
            lon >= b[0] - margin
                && lat >= b[1] - margin
                && lon <= b[2] + margin
                && lat <= b[3] + margin
        };
        if self.boxes.is_empty() {
            self.bounds.as_ref().is_some_and(inside)
        } else {
            self.boxes.iter().any(inside)
        }
    }

    /// Area (square degrees) of the smallest of the region's boxes (or its bounds
    /// when it lists none) holding the point, or `None` when none does.
    pub fn area_at(&self, lat: f64, lon: f64) -> Option<f64> {
        let boxes = if self.boxes.is_empty() {
            self.bounds.as_slice()
        } else {
            self.boxes.as_slice()
        };
        boxes
            .iter()
            .filter(|b| lon >= b[0] && lat >= b[1] && lon <= b[2] && lat <= b[3])
            .map(|b| (b[2] - b[0]) * (b[3] - b[1]))
            .min_by(f64::total_cmp)
    }

    /// Area (square degrees) of all the region's boxes (or its bounds), counting
    /// overlaps twice: which of two regions is the bigger one.
    pub fn total_area(&self) -> f64 {
        let boxes = if self.boxes.is_empty() {
            self.bounds.as_slice()
        } else {
            self.boxes.as_slice()
        };
        boxes.iter().map(|b| (b[2] - b[0]) * (b[3] - b[1])).sum()
    }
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
    /// `prepstick` (when missing) or `protomaps`.
    #[serde(default)]
    pub schema: Option<String>,
    #[serde(default)]
    pub overview: bool,
    /// Boxes the region covers (region add-ons); missing means its tile bounds.
    #[serde(default)]
    pub boxes: Vec<[f64; 4]>,
    /// Markdown credits section, added to `ATTRIBUTION.md` when it is not there.
    #[serde(default)]
    pub credits_md: Option<String>,
    /// `false` when the gazetteer has no OpenStreetMap safety places (region
    /// add-ons built without an OSM extract). Missing means it has them.
    #[serde(default)]
    pub safety_pois: Option<bool>,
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
    /// A point is outside every detailed region; only the world overview has it.
    NoDetail,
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
            Self::NoDetail => write!(f, "{WORLD_ONLY_NOTICE} It has no directions."),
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
        schema: SCHEMA_PREPSTICK.to_string(),
        overview: false,
        boxes: Vec::new(),
        credits_md: None,
        safety_pois: true,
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
                            r.overview = meta.overview;
                            r.boxes = meta
                                .boxes
                                .into_iter()
                                .filter(|b| b[0] < b[2] && b[1] < b[3])
                                .collect();
                            r.credits_md = meta.credits_md.filter(|m| !m.trim().is_empty());
                            r.safety_pois = meta.safety_pois.unwrap_or(true);
                            match meta.schema.as_deref() {
                                None | Some(SCHEMA_PREPSTICK) => {}
                                Some(SCHEMA_PROTOMAPS) => r.schema = SCHEMA_PROTOMAPS.into(),
                                Some(other) => maps
                                    .problems
                                    .push(format!("{file}: unknown schema {other:?}")),
                            }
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
        for g in &mut maps.gazetteers {
            g.overview = regions.get(&g.region).is_some_and(|r| r.overview);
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
        if self.has_overview()
            && !(self.in_detail(from.0, from.1, ROUTE_MARGIN_DEG)
                && self.in_detail(to.0, to.1, ROUTE_MARGIN_DEG))
        {
            return Err(RouteFailure::NoDetail);
        }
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

    /// `ATTRIBUTION.md` from the maps folder (or an empty string), followed by the
    /// credits of any region whose `region-<id>.json` carries a section the file does
    /// not have yet (a region add-on installed after the file was written).
    pub fn attribution_md(&self) -> String {
        let mut md = std::fs::read_to_string(self.dir.join("ATTRIBUTION.md")).unwrap_or_default();
        for c in self.regions.iter().filter_map(|r| r.credits_md.as_deref()) {
            if !md.contains(c.trim()) {
                if !md.is_empty() && !md.ends_with("\n\n") {
                    md.push_str(if md.ends_with('\n') { "\n" } else { "\n\n" });
                }
                md.push_str(c.trim());
                md.push('\n');
            }
        }
        md
    }

    /// True when the world overview pack is on the stick.
    pub fn has_overview(&self) -> bool {
        self.regions.iter().any(|r| r.overview)
    }

    /// Regions with detail (every pack but the world overview).
    pub fn detailed(&self) -> impl Iterator<Item = &RegionPack> {
        self.regions.iter().filter(|r| !r.overview)
    }

    /// Is the point within `margin` degrees of a detailed region (its boxes, or its
    /// bounds when it lists none)?
    pub fn in_detail(&self, lat: f64, lon: f64, margin: f64) -> bool {
        self.detailed().any(|r| r.covers(lat, lon, margin))
    }

    /// The detailed regions holding the point, the most specific first: the one
    /// with the smallest box (or bounds) around it, so a county topo pack comes
    /// before its state add-on and a state before the North America pack. When
    /// the boxes are the same size (North America's Hawaii box is the Hawaii
    /// add-on's), the smaller region comes first.
    pub fn detailed_at(&self, lat: f64, lon: f64) -> Vec<&RegionPack> {
        let mut holding: Vec<(&RegionPack, f64)> = self
            .detailed()
            .filter_map(|r| r.area_at(lat, lon).map(|a| (r, a)))
            .collect();
        holding.sort_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| a.0.total_area().total_cmp(&b.0.total_area()))
        });
        holding.into_iter().map(|(r, _)| r).collect()
    }

    /// The detailed region holding the point whose place list has few safety
    /// places (no OSM hospitals, pharmacies, shelters), when no other detailed
    /// region holding the point has them.
    pub fn sparse_safety_at(&self, lat: f64, lon: f64) -> Option<&RegionPack> {
        let holding = self.detailed_at(lat, lon);
        if holding.iter().any(|r| r.safety_pois) {
            return None;
        }
        holding.into_iter().next()
    }

    /// FTS candidates across every region's gazetteer, unranked.
    pub fn candidates(&self, query: &str) -> anyhow::Result<Vec<(Place, f64)>> {
        let mut out = Vec::new();
        for g in &self.gazetteers {
            out.extend(g.candidates(query)?);
        }
        Ok(out)
    }

    /// Place search: matches from the detailed regions first, then from the world
    /// overview. Within each group the best text match comes first; with an `origin`,
    /// regional matches are nearest first (with their straight-line distance in km),
    /// and world matches are exact names first, then names that start with the query,
    /// then the rest, each nearest first. Every
    /// word must match; when no place in any group matches them all, any word may.
    /// `skip` drops candidates (for example the town measured from).
    pub fn find(
        &self,
        query: &str,
        origin: Option<(f64, f64)>,
        skip: impl Fn(&Place) -> bool,
        limit: usize,
    ) -> anyhow::Result<Vec<(Place, Option<f64>)>> {
        let mut groups: [Vec<(Place, f64)>; 2] = [Vec::new(), Vec::new()];
        for all in [true, false] {
            for g in &self.gazetteers {
                // Regional matches are listed nearest first, so near a point the
                // candidates are the nearest matches, not the best text matches.
                let hits = match origin {
                    Some((lat, lon)) if !g.overview => g.matches_near(query, all, lat, lon)?,
                    _ => g.matches(query, all)?,
                };
                groups[usize::from(g.overview)].extend(hits);
            }
            if groups.iter().any(|v| !v.is_empty()) || gazetteer::tokens(query).len() < 2 {
                break;
            }
        }
        let mut out: Vec<(Place, Option<f64>)> = Vec::new();
        for (group, hits) in groups.into_iter().enumerate() {
            let world = group == 1;
            let mut v: Vec<(Place, Option<f64>)> = gazetteer::rank(query, hits, usize::MAX)
                .into_iter()
                .filter(|p| !skip(p))
                .map(|p| {
                    let d = origin.map(|(lat, lon)| gazetteer::distance_km(lat, lon, p.lat, p.lon));
                    (p, d)
                })
                .collect();
            if origin.is_some() {
                // In the world list a town named exactly so comes before a longer name
                // that starts the same ("Paris" before "Paris 12e Arrondissement"),
                // then the nearest. Regional places stay nearest first: unnamed POIs
                // carry their kind as a name ("Gas station"), and a nearer named one
                // must not drop below them.
                v.sort_by(|a, b| {
                    let tier = |p: &Place| {
                        if world {
                            gazetteer::name_tier(query, &p.name)
                        } else {
                            0
                        }
                    };
                    tier(&a.0)
                        .cmp(&tier(&b.0))
                        .then(a.1.unwrap_or(0.0).total_cmp(&b.1.unwrap_or(0.0)))
                });
            }
            // A town in a detailed region is often in the world list too.
            v.retain(|(p, _)| {
                !(p.overview
                    && out.iter().any(|(q, _)| {
                        q.name.eq_ignore_ascii_case(&p.name)
                            && gazetteer::distance_km(q.lat, q.lon, p.lat, p.lon) < DUPLICATE_KM
                    }))
            });
            out.extend(v);
            if out.len() >= limit {
                break;
            }
        }
        out.truncate(limit);
        Ok(out)
    }

    /// Place search for the UI: regional matches first, then world ones.
    pub fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<Place>> {
        Ok(self
            .find(query, None, |_| false, limit)?
            .into_iter()
            .map(|(p, _)| p)
            .collect())
    }

    /// Place search sorted by distance from a point (for "near the map centre"),
    /// regional matches first, then world ones.
    pub fn search_near(
        &self,
        query: &str,
        lat: f64,
        lon: f64,
        limit: usize,
    ) -> anyhow::Result<Vec<(Place, f64)>> {
        Ok(self
            .find(query, Some((lat, lon)), |_| false, limit)?
            .into_iter()
            .map(|(p, d)| (p, d.unwrap_or(0.0)))
            .collect())
    }

    /// Places of the given kinds (any kind when empty) nearest to a point, closest
    /// first, with distance and direction from the point. From the detailed
    /// regions, or from the world overview when `overview` is set.
    pub fn nearest(
        &self,
        lat: f64,
        lon: f64,
        kinds: &[&str],
        limit: usize,
    ) -> anyhow::Result<Vec<NearPlace>> {
        self.nearest_in(false, lat, lon, kinds, limit, f64::INFINITY)
    }

    fn nearest_in(
        &self,
        overview: bool,
        lat: f64,
        lon: f64,
        kinds: &[&str],
        limit: usize,
        within: f64,
    ) -> anyhow::Result<Vec<NearPlace>> {
        self.nearest_where(|g| g.overview == overview, lat, lon, kinds, limit, within)
    }

    /// [`Maps::nearest`] over the gazetteers `keep` accepts, no farther than
    /// `within` degrees (see [`Gazetteer::nearest_within`]).
    fn nearest_where(
        &self,
        keep: impl Fn(&Gazetteer) -> bool,
        lat: f64,
        lon: f64,
        kinds: &[&str],
        limit: usize,
        within: f64,
    ) -> anyhow::Result<Vec<NearPlace>> {
        let mut all = Vec::new();
        for g in self.gazetteers.iter().filter(|g| keep(g)) {
            // A few extra: the same place mapped as a node and an area is one place.
            all.extend(g.nearest_within(lat, lon, kinds, limit * 2 + 2, within)?);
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
        let region = self.detailed_at(lat, lon).first().map(|r| r.name.clone());
        let has_bounds = self.detailed().any(|r| r.bounds.is_some());
        let inside = self.in_detail(lat, lon, SPOT_OUTSIDE_MARGIN_DEG)
            || (!has_bounds && !self.has_overview());
        let mut spot = Spot {
            lat,
            lon,
            region,
            outside_region: !inside,
            overview: false,
            notice: None,
            nearby: Vec::new(),
            nearest: BTreeMap::new(),
        };
        if inside {
            // Only the regions around the point: with add-ons on two continents, the
            // nearest pharmacy must not come from the other one.
            let around: Vec<&str> = self
                .detailed()
                .filter(|r| !has_bounds || r.covers(lat, lon, SPOT_OUTSIDE_MARGIN_DEG))
                .map(|r| r.id.as_str())
                .collect();
            let keep = |g: &Gazetteer| !g.overview && around.contains(&g.region.as_str());
            // Within SPOT_NEARBY_KM only, so a point far out at sea does not look
            // through every place of every kind.
            let mut nearby =
                self.nearest_where(keep, lat, lon, &[], SPOT_NEARBY, SPOT_NEARBY_DEG)?;
            nearby.retain(|p| p.distance_km <= SPOT_NEARBY_KM);
            spot.nearby = nearby;
            if let Some(r) = self.sparse_safety_at(lat, lon) {
                spot.notice = Some(sparse_safety_notice(&r.name));
            }
            for (key, kinds) in SPOT_KINDS {
                if let Some(p) = self
                    .nearest_where(keep, lat, lon, kinds, 1, f64::INFINITY)?
                    .into_iter()
                    .next()
                {
                    spot.nearest.insert(*key, p);
                }
            }
        } else if self.has_overview() {
            // Outside every detailed region: towns from the world list only, no
            // hospitals, shelters or water (the world map does not have them).
            spot.overview = true;
            spot.notice = Some(WORLD_ONLY_NOTICE.to_string());
            let mut nearby = self.nearest_in(true, lat, lon, &[], SPOT_NEARBY, SPOT_NEARBY_DEG)?;
            nearby.retain(|p| p.distance_km <= SPOT_NEARBY_KM);
            spot.nearby = nearby;
            if let Some(p) = self
                .nearest_in(true, lat, lon, SPOT_KINDS[0].1, 1, SPOT_OVERVIEW_TOWN_DEG)?
                .into_iter()
                .find(|p| p.distance_km <= SPOT_OVERVIEW_TOWN_KM)
            {
                spot.nearest.insert(SPOT_KINDS[0].0, p);
            }
        }
        // Far outside every region and no world map: no list of places far away.
        Ok(spot)
    }
}

/// Said for a point in a region add-on built without OpenStreetMap safety places:
/// a far hospital or pharmacy in its place list may not be the nearest one.
pub fn sparse_safety_notice(region: &str) -> String {
    format!(
        "The place list for {region} has few or no hospitals, pharmacies, or shelters (the map may still draw them), so one listed far away may not be the nearest."
    )
}

/// A world-list town this close (km) to a regional match of the same name is the
/// same place, and is left out of search results.
pub const DUPLICATE_KM: f64 = 10.0;

/// Outside every detailed region, the nearest world-list town is given only when it
/// is this close (km).
pub const SPOT_OVERVIEW_TOWN_KM: f64 = 50.0;

/// A spot this far (degrees, about 10 km) or more outside every region's bounds is
/// outside the map: [`Maps::spot`] lists no places for it.
pub const SPOT_OUTSIDE_MARGIN_DEG: f64 = 0.1;

/// Closest places of any kind listed for a spot.
pub const SPOT_NEARBY: usize = 6;
/// Only places this close count as "nearby".
pub const SPOT_NEARBY_KM: f64 = 8.0;
/// How far (degrees of latitude) the "nearby" search looks: [`SPOT_NEARBY_KM`]
/// with room to spare (a degree is about 111 km).
const SPOT_NEARBY_DEG: f64 = 0.1;
/// The same for [`SPOT_OVERVIEW_TOWN_KM`].
const SPOT_OVERVIEW_TOWN_DEG: f64 = 0.5;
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
    /// The point is outside every detailed region (by [`SPOT_OUTSIDE_MARGIN_DEG`]).
    /// `nearby` and `nearest` are then empty, unless `overview` is set.
    pub outside_region: bool,
    /// Outside every detailed region, but on the world overview: `nearby` and the
    /// `settlement` entry of `nearest` come from the world list of towns.
    pub overview: bool,
    /// [`WORLD_ONLY_NOTICE`] when `overview` is set; [`sparse_safety_notice`]
    /// inside a region whose place list has few safety places.
    pub notice: Option<String>,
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

    /// The fixture plus a world overview pack: towns only, with areas.
    fn with_world() -> (tempfile::TempDir, Maps) {
        let (dir, _) = fixture();
        let d = dir.path();
        let g = GazetteerWriter::create(&d.join("gazetteer-world.sqlite")).unwrap();
        for (name, kind, lat, lon, imp, area) in [
            (
                "Asheville",
                "city",
                35.6009,
                -82.5540,
                150,
                "North Carolina, United States",
            ),
            (
                "Paris",
                "city",
                48.8534,
                2.3488,
                166,
                "Île-de-France, France",
            ),
            (
                "Paris",
                "town",
                33.6609,
                -95.5555,
                124,
                "Texas, United States",
            ),
            (
                "Lyon",
                "city",
                45.7485,
                4.8467,
                156,
                "Auvergne-Rhône-Alpes, France",
            ),
            (
                "Spring Hill",
                "town",
                35.7512,
                -86.9300,
                120,
                "Tennessee, United States",
            ),
            (
                "Paris 12e Arrondissement",
                "suburb",
                48.8350,
                2.4213,
                100,
                "Île-de-France, France",
            ),
            (
                "Seyssinet-Pariset",
                "town",
                45.1786,
                5.6985,
                110,
                "Auvergne-Rhône-Alpes, France",
            ),
        ] {
            g.add_place(name, kind, lat, lon, imp, Some(area)).unwrap();
        }
        g.finish().unwrap();
        std::fs::write(
            d.join("basemap-world.pmtiles"),
            pmtiles::fake_header(1, 0, 8, [-180.0, -85.05, 180.0, 85.05]),
        )
        .unwrap();
        std::fs::write(
            d.join("region-world.json"),
            r#"{"name":"World overview","built":"2026-11-16","schema":"protomaps","overview":true,"attribution":["GeoNames (CC BY 4.0)"]}"#,
        )
        .unwrap();
        let maps = Maps::open(d).unwrap();
        (dir, maps)
    }

    #[test]
    fn world_overview_is_listed_but_not_detailed() {
        let (_d, maps) = with_world();
        assert!(maps.has_overview());
        let w = maps.regions().iter().find(|r| r.id == "world").unwrap();
        assert!(w.overview);
        assert_eq!(w.schema, SCHEMA_PROTOMAPS);
        assert_eq!(w.gazetteer.as_ref().unwrap().place_count, 7);
        let t = maps.regions().iter().find(|r| r.id == "test").unwrap();
        assert!(!t.overview);
        assert_eq!(t.schema, SCHEMA_PREPSTICK);
        assert_eq!(maps.detailed().count(), 1);
        assert!(maps.in_detail(35.6, -82.55, 0.0));
        assert!(!maps.in_detail(48.85, 2.35, 0.1));
    }

    /// The world fixture plus a Protomaps region add-on made of two boxes, with
    /// its own credits.
    fn with_addon() -> (tempfile::TempDir, Maps) {
        let (dir, _) = with_world();
        let d = dir.path();
        let g = GazetteerWriter::create(&d.join("gazetteer-nordic.sqlite")).unwrap();
        g.add_place("Reykjavik", "city", 64.1355, -21.8954, 150, Some("Iceland"))
            .unwrap();
        g.add_place("Oslo", "city", 59.9127, 10.7461, 160, Some("Norway"))
            .unwrap();
        g.finish().unwrap();
        std::fs::write(
            d.join("basemap-nordic.pmtiles"),
            pmtiles::fake_header(1, 0, 15, [-24.6, 53.8, 31.6, 71.2]),
        )
        .unwrap();
        std::fs::write(
            d.join("region-nordic.json"),
            r###"{"name":"Nordic and Baltic","schema":"protomaps","boxes":[[4.5,53.8,31.6,71.2],[-24.6,63.2,-13.4,66.6]],"credits_md":"## Region add-on: Nordic and Baltic\n\n- Tiles: Protomaps basemap."}"###,
        )
        .unwrap();
        std::fs::write(d.join("ATTRIBUTION.md"), "# Map data credits\n").unwrap();
        let maps = Maps::open(d).unwrap();
        (dir, maps)
    }

    #[test]
    fn addon_without_osm_safety_places_says_so() {
        let (dir, maps) = with_addon();
        let n = maps.regions().iter().find(|r| r.id == "nordic").unwrap();
        assert!(n.safety_pois, "missing means it has them");
        assert!(maps.sparse_safety_at(64.13, -21.9).is_none());
        let region = dir.path().join("region-nordic.json");
        let text = std::fs::read_to_string(&region).unwrap();
        std::fs::write(&region, text.replacen('{', r#"{"safety_pois":false,"#, 1)).unwrap();
        let maps = Maps::open(dir.path()).unwrap();
        assert_eq!(
            maps.sparse_safety_at(64.13, -21.9).map(|r| r.id.as_str()),
            Some("nordic")
        );
        // The topo test region has its OSM places.
        assert!(maps.sparse_safety_at(35.6, -82.55).is_none());
        let s = maps.spot(64.13, -21.9).unwrap();
        assert_eq!(
            s.notice.as_deref(),
            Some(sparse_safety_notice("Nordic and Baltic").as_str())
        );
        assert!(maps.spot(35.6, -82.55).unwrap().notice.is_none());
        let out = tools::execute(&maps, r#"{"query":"hospital"}"#, Some((64.13, -21.9)));
        assert!(
            out.content
                .contains("few or no hospitals, pharmacies, or shelters"),
            "{}",
            out.content
        );
        let out = tools::execute(&maps, r#"{"query":"hospital"}"#, Some((35.6, -82.55)));
        assert!(!out.content.contains("few or no hospitals"));
    }

    #[test]
    fn region_addons_are_detailed_within_their_boxes() {
        let (_d, maps) = with_addon();
        let n = maps.regions().iter().find(|r| r.id == "nordic").unwrap();
        assert!(!n.overview && n.schema == SCHEMA_PROTOMAPS);
        assert_eq!(n.boxes.len(), 2);
        assert_eq!(maps.detailed().count(), 2);
        // Oslo and Reykjavik are in a box; Edinburgh is inside the bounds but in no box.
        assert!(maps.in_detail(59.91, 10.75, 0.0));
        assert!(maps.in_detail(64.13, -21.9, 0.0));
        assert!(!maps.in_detail(55.95, -3.19, 0.0));
        let s = maps.spot(55.95, -3.19).unwrap();
        assert!(s.outside_region && s.overview && s.region.is_none());
        let s = maps.spot(64.13, -21.9).unwrap();
        assert_eq!(s.region.as_deref(), Some("Nordic and Baltic"));
        assert_eq!(s.nearest["settlement"].name, "Reykjavik");
        // The test region's hospital in North Carolina is not "nearest" to Iceland.
        assert!(!s.nearest.contains_key("hospital"), "{:?}", s.nearest);
        // Search lists the add-on's places as regional matches, before world ones.
        let hits = maps.search("oslo", 5).unwrap();
        assert_eq!(hits[0].region, "nordic");
        assert!(!hits[0].overview);
        // The add-on's credits follow the file's, once.
        let md = maps.attribution_md();
        assert!(md.starts_with("# Map data credits\n\n## Region add-on: Nordic and Baltic"));
        std::fs::write(maps.dir().join("ATTRIBUTION.md"), &md).unwrap();
        assert_eq!(maps.attribution_md(), md);
        // The boxes reach the UI; packs without them leave the field out.
        let v = serde_json::to_value(maps.regions()).unwrap();
        let by_id = |id: &str| {
            v.as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(by_id("nordic")["boxes"][1][0], -24.6);
        assert!(by_id("test").get("boxes").is_none());
        assert!(by_id("nordic").get("credits_md").is_none());
    }

    #[test]
    fn search_lists_regional_matches_before_world_ones() {
        let (_d, maps) = with_world();
        // The world copy of Asheville is the same town: left out.
        let hits = maps.search("asheville", 5).unwrap();
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].region, "test");
        // Regional first, even when a world town matches better by name.
        let hits = maps.search("spring", 5).unwrap();
        assert_eq!(hits[0].name, "Mount Mitchell State Park Spring");
        assert_eq!(hits.last().unwrap().name, "Spring Hill");
        assert!(hits.last().unwrap().overview);
        // Bigger towns first among world matches; the area tells them apart.
        let hits = maps.search("paris", 2).unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].area.as_deref(), Some("Île-de-France, France"));
        assert!(hits.iter().all(|p| p.overview));
        // Area words are searchable.
        let hits = maps.search("paris texas", 5).unwrap();
        assert_eq!(hits[0].area.as_deref(), Some("Texas, United States"));
        // Near a point: still regional first, then world by distance.
        let near = maps.search_near("paris", 35.6, -82.55, 5).unwrap();
        assert!(near[0].0.area.as_deref().unwrap().starts_with("Texas"));
        assert!(near[0].1 < near[1].1);
        // From Lyon: Paris itself first, before nearer names that only contain it.
        let near = maps.search_near("paris", 45.75, 4.85, 5).unwrap();
        assert_eq!(near[0].0.area.as_deref(), Some("Île-de-France, France"));
        assert_eq!(near[0].0.name, "Paris");
        assert_eq!(near[2].0.name, "Paris 12e Arrondissement");
        // Kinds the world list does not have stay regional.
        assert!(
            maps.search("hospital", 5)
                .unwrap()
                .iter()
                .all(|p| !p.overview)
        );
        let v = serde_json::to_value(&hits[0]).unwrap();
        assert_eq!(v["overview"], true);
        let v = serde_json::to_value(&maps.search("weaverville", 1).unwrap()[0]).unwrap();
        assert!(
            v.get("overview").is_none() && v.get("area").is_none(),
            "{v}"
        );
    }

    #[test]
    fn spot_outside_detail_says_world_map_only() {
        let (_d, maps) = with_world();
        let s = maps.spot(48.86, 2.35).unwrap();
        assert!(s.outside_region && s.overview);
        assert_eq!(s.notice.as_deref(), Some(WORLD_ONLY_NOTICE));
        assert!(s.region.is_none());
        assert_eq!(s.nearest["settlement"].name, "Paris");
        assert_eq!(s.nearest.len(), 1, "no safety places from the world list");
        assert_eq!(s.nearby[0].name, "Paris");
        // Mid ocean: said so, and no town hundreds of km away.
        let s = maps.spot(-33.9, 151.2).unwrap();
        assert!(s.overview && s.nearest.is_empty() && s.nearby.is_empty());
        // Inside the detailed region: as before, with no world towns.
        let s = maps.spot(35.60, -82.551).unwrap();
        assert!(!s.outside_region && !s.overview && s.notice.is_none());
        assert_eq!(s.nearest["settlement"].name, "Asheville");
        assert!(s.nearest.contains_key("hospital"));
    }

    #[test]
    fn tools_mark_world_results_and_routes_say_no_detail() {
        let (d, _) = with_world();
        std::fs::write(d.path().join("roads-test.bin"), roads::tests::town_bytes()).unwrap();
        let maps = Maps::open(d.path()).unwrap();
        let out = tools::execute(&maps, r#"{"query":"Lyon"}"#, None);
        assert!(
            out.content
                .contains("Lyon, Auvergne-Rhône-Alpes, France (city, world map only)"),
            "{}",
            out.content
        );
        assert!(out.content.contains("towns and main roads only"));
        assert!(out.show.unwrap().zoom <= 10.0);
        let out = tools::execute(&maps, r#"{"query":"hospital","near":"Weaverville"}"#, None);
        assert!(!out.content.contains("world map"), "{}", out.content);
        assert_eq!(
            maps.route((35.6002, -82.5501), (48.85, 2.35), Profile::Car),
            Err(RouteFailure::NoDetail)
        );
        assert!(
            RouteFailure::NoDetail
                .to_string()
                .starts_with(WORLD_ONLY_NOTICE)
        );
        let out = tools::directions(&maps, r#"{"to":"Lyon"}"#, Some((35.6002, -82.5501)));
        assert!(
            out.content.starts_with("No route by road"),
            "{}",
            out.content
        );
        assert!(out.content.contains(WORLD_ONLY_NOTICE), "{}", out.content);
        // Still routes inside the region.
        assert!(
            maps.route((35.6002, -82.5501), (35.61, -82.531), Profile::Car)
                .is_ok()
        );
        let prompt = tools::system_prompt(&maps);
        assert!(
            prompt.contains(
                "map of Test County, plus a world map that shows towns and main roads only"
            ),
            "{prompt}"
        );
    }

    #[test]
    fn find_place_says_when_origin_is_outside_detail() {
        let (_d, maps) = with_world();
        let out = tools::execute(&maps, r#"{"query":"hospital"}"#, Some((48.86, 2.35)));
        assert!(
            out.content
                .contains("The user's marked spot is outside every detailed region"),
            "{}",
            out.content
        );
        assert!(out.content.contains(WORLD_ONLY_NOTICE), "{}", out.content);
        let out = tools::execute(&maps, r#"{"query":"hospital","near":"Lyon"}"#, None);
        assert!(
            out.content
                .contains("Lyon is outside every detailed region"),
            "{}",
            out.content
        );
        // Inside the region: no such note.
        let out = tools::execute(&maps, r#"{"query":"hospital"}"#, Some((35.6, -82.55)));
        assert!(!out.content.contains("outside every"), "{}", out.content);
    }

    /// A region on the road grid with unnamed gas stations (named for their kind by
    /// map-build) farther from the start than a named one.
    fn gas_fixture() -> (tempfile::TempDir, Maps) {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let g = GazetteerWriter::create(&d.join("gazetteer-gas.sqlite")).unwrap();
        for (name, kind, lat, lon) in [
            ("Gas station", "fuel", 35.61, -82.53),
            ("Gas station", "fuel", 35.60, -82.53),
            ("Gas station", "fuel", 35.61, -82.54),
            ("Ingles Gas Express", "fuel", 35.60, -82.54),
        ] {
            g.add(name, kind, lat, lon).unwrap();
        }
        g.set_meta("region", "gas").unwrap();
        g.finish().unwrap();
        std::fs::write(
            d.join("basemap-gas.pmtiles"),
            pmtiles::fake_header(1, 0, 13, [-82.6, 35.55, -82.5, 35.65]),
        )
        .unwrap();
        std::fs::write(d.join("roads-gas.bin"), roads::tests::town_bytes()).unwrap();
        let maps = Maps::open(d).unwrap();
        (dir, maps)
    }

    #[test]
    fn kind_search_near_a_point_is_nearest_first() {
        let (_d, maps) = gas_fixture();
        let start = (35.6002, -82.5501);
        let near = maps
            .search_near("gas station", start.0, start.1, 5)
            .unwrap();
        assert_eq!(near[0].0.name, "Ingles Gas Express", "{near:?}");
        assert!(near.windows(2).all(|w| w[0].1 <= w[1].1), "{near:?}");
        let out = tools::execute(&maps, r#"{"query":"gas station"}"#, Some(start));
        assert_eq!(
            out.show.unwrap().name,
            "Ingles Gas Express",
            "{}",
            out.content
        );
        let out = tools::directions(&maps, r#"{"to":"gas station"}"#, Some(start));
        assert!(
            out.content.contains("to Ingles Gas Express"),
            "{}",
            out.content
        );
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
