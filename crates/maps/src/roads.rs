//! Offline directions over a road graph built from the region's OSM extract.
//!
//! `roads-<region>.bin` (written by `tools/map-build`, step `roads`) holds junction
//! nodes, edges with street names and geometry, and one contraction hierarchy per
//! profile (car and foot), prepared with `fast_paths` at build time. A query snaps
//! both points to the nearest usable road, runs one many-to-many CH query from the
//! snapped edge's two ends to the other edge's two ends, and turns the path into
//! steps with street names.
//!
//! The graph knows nothing about closures, floods, or damage. Every answer that
//! uses it says so (see [`NOTICE`]).
//!
//! Not modelled: turn restrictions (the CH is node based), traffic, time of day,
//! barriers on nodes (gates, bollards), ferries.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, bail};
use fast_paths::{FastGraph, InputGraph, PathCalculator};
use serde::{Deserialize, Serialize};

use crate::gazetteer::compass;

/// First bytes of a roads file. The rest is a gzip stream of the postcard body.
pub const MAGIC: &[u8; 8] = b"PSROADS1";
pub const FORMAT_VERSION: u32 = 1;
/// Shown with every route, in the UI and in the chat tool result.
pub const NOTICE: &str = "Roads may be closed or damaged after a disaster, and these directions do not know it. Check the way ahead and follow official detours.";
/// Coordinates are stored as integers of 1e-6 degrees (about 0.1 m).
const SCALE: f64 = 1e6;
/// Farthest a start or end point may be from a usable road.
pub const MAX_SNAP_M: f64 = 3000.0;
/// Spatial index cell, in degrees.
const CELL_DEG: f64 = 0.005;
const M_PER_DEG_LAT: f64 = 110_574.0;
const M_PER_DEG_LON_EQ: f64 = 111_320.0;

// Edge flags.
const CAR_FWD: u8 = 1;
const CAR_BWD: u8 = 2;
const FOOT: u8 = 4;
/// The edge is in a routable car (foot) network: the largest connected one, or
/// another with at least [`MIN_NETWORK_EDGES`] edges and [`MIN_NETWORK_SHARE`] of
/// them (New Zealand's South Island beside the North Island). Only those are
/// snapped to; points on two different networks get "not connected".
const CAR_MAIN: u8 = 8;
const FOOT_MAIN: u8 = 16;
/// A network apart from the largest is routable with at least this many edges...
const MIN_NETWORK_EDGES: u64 = 1000;
/// ...and at least this share of the profile's edges.
const MIN_NETWORK_SHARE: f64 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    Car,
    Foot,
}

impl Profile {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "car" | "drive" | "driving" | "auto" => Some(Self::Car),
            "foot" | "walk" | "walking" | "hike" | "hiking" => Some(Self::Foot),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Car => "car",
            Self::Foot => "foot",
        }
    }
}

/// OSM `highway` values the graph keeps, by index.
pub const CLASSES: &[&str] = &[
    "motorway",
    "motorway_link",
    "trunk",
    "trunk_link",
    "primary",
    "primary_link",
    "secondary",
    "secondary_link",
    "tertiary",
    "tertiary_link",
    "unclassified",
    "residential",
    "living_street",
    "service",
    "road",
    "track",
    "path",
    "footway",
    "pedestrian",
    "steps",
    "bridleway",
    "cycleway",
];

fn class_idx(highway: &str) -> Option<u8> {
    CLASSES.iter().position(|c| *c == highway).map(|i| i as u8)
}

fn class_name(class: u8) -> &'static str {
    CLASSES.get(class as usize).copied().unwrap_or("road")
}

/// Typical car speed by road class, km/h, when the way has no usable `maxspeed`.
fn car_speed(class: &str) -> Option<f64> {
    Some(match class {
        "motorway" => 105.0,
        "motorway_link" => 60.0,
        "trunk" => 85.0,
        "trunk_link" => 50.0,
        "primary" => 70.0,
        "primary_link" => 45.0,
        "secondary" => 60.0,
        "secondary_link" => 40.0,
        "tertiary" => 50.0,
        "tertiary_link" => 35.0,
        "unclassified" => 40.0,
        "residential" => 35.0,
        "living_street" => 15.0,
        "service" => 20.0,
        "road" => 30.0,
        _ => return None,
    })
}

/// Walking speed by class, km/h.
fn foot_speed(class: &str) -> Option<f64> {
    match class {
        "motorway" | "motorway_link" => None,
        "steps" => Some(2.5),
        "track" | "path" | "bridleway" => Some(4.0),
        _ => Some(5.0),
    }
}

/// `maxspeed` in km/h: "35 mph", "50", "50 km/h". Anything else (none, signals,
/// walk) gives `None`.
pub fn parse_maxspeed(v: &str) -> Option<f64> {
    let v = v.trim().to_ascii_lowercase();
    let (num, mph) = if let Some(n) = v.strip_suffix("mph") {
        (n.trim(), true)
    } else if let Some(n) = v.strip_suffix("km/h").or_else(|| v.strip_suffix("kmh")) {
        (n.trim(), false)
    } else {
        (v.as_str(), false)
    };
    let n: f64 = num.parse().ok()?;
    let kmh = if mph { n * 1.609_344 } else { n };
    (5.0..=140.0).contains(&kmh).then_some(kmh)
}

/// Who may use a way, and how fast.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Access {
    pub class: u8,
    /// Car speed (km/h) and allowed directions (forward, backward).
    pub car: Option<(f64, bool, bool)>,
    pub foot: Option<f64>,
}

/// Classify an OSM way from its tags. `None`: not part of the graph.
pub fn access<'a>(tag: impl Fn(&str) -> Option<&'a str>) -> Option<Access> {
    let highway = tag("highway")?;
    let class = class_idx(highway)?;
    if tag("area") == Some("yes") {
        return None;
    }
    if highway == "service"
        && matches!(
            tag("service"),
            Some("driveway" | "parking_aisle" | "drive-through" | "emergency_access")
        )
    {
        return None;
    }
    let closed = |v: Option<&str>| matches!(v, Some("no" | "private"));
    let open = |v: Option<&str>| {
        matches!(
            v,
            Some("yes" | "designated" | "permissive" | "destination" | "official")
        )
    };
    let general_closed = closed(tag("access"));

    let car = car_speed(highway).and_then(|default| {
        let mv = tag("motorcar").or(tag("motor_vehicle")).or(tag("vehicle"));
        if closed(mv) || (general_closed && !open(mv)) {
            return None;
        }
        let mut kmh = tag("maxspeed").and_then(parse_maxspeed).unwrap_or(default);
        if matches!(
            tag("surface"),
            Some("unpaved" | "gravel" | "dirt" | "ground" | "compacted" | "fine_gravel")
        ) {
            kmh = kmh.min(30.0);
        }
        let implied = matches!(highway, "motorway" | "motorway_link")
            || matches!(tag("junction"), Some("roundabout" | "circular"));
        let (fwd, bwd) = match tag("oneway") {
            Some("yes" | "1" | "true") => (true, false),
            Some("-1" | "reverse") => (false, true),
            Some("reversible" | "alternating") => return None,
            Some("no" | "false" | "0") => (true, true),
            _ if implied => (true, false),
            _ => (true, true),
        };
        Some((kmh, fwd, bwd))
    });
    let foot = foot_speed(highway)
        .or_else(|| open(tag("foot")).then_some(5.0))
        .filter(|_| {
            let f = tag("foot");
            !(closed(f) || (general_closed && !open(f)))
        });
    if car.is_none() && foot.is_none() {
        return None;
    }
    Some(Access { class, car, foot })
}

/// Street label for a way: "Name (ref)", the name, the ref, or empty.
pub fn way_label<'a>(tag: impl Fn(&str) -> Option<&'a str>) -> String {
    let name = tag("name").map(str::trim).filter(|s| !s.is_empty());
    let r = tag("ref")
        .map(|r| r.split(';').map(str::trim).collect::<Vec<_>>().join(", "))
        .filter(|s| !s.is_empty());
    match (name, r) {
        (Some(n), Some(r)) if !n.contains(&r) => format!("{n} ({r})"),
        (Some(n), _) => n.to_string(),
        (None, Some(r)) => r,
        (None, None) => String::new(),
    }
}

// ---------- file format ----------

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct EdgeRec {
    a: u32,
    b: u32,
    /// Length in decimetres.
    len_dm: u32,
    /// Full-edge travel time in deciseconds; 0 when the profile cannot use it.
    car_ds: u32,
    foot_ds: u32,
    name: u32,
    /// First interior vertex in `geom`, and how many.
    geom: u32,
    ngeom: u32,
    class: u8,
    flags: u8,
}

#[derive(Serialize, Deserialize)]
struct FileBody {
    version: u32,
    built: String,
    bounds: [f64; 4],
    names: Vec<String>,
    /// Junction nodes: lat, lon pairs in 1e-6 degrees, each pair delta coded from the last.
    nodes: Vec<i32>,
    edges: Vec<EdgeRec>,
    /// Interior vertices of every edge, coded like `nodes`.
    geom: Vec<i32>,
    #[serde(
        serialize_with = "fast_paths::serialize_32",
        deserialize_with = "fast_paths::deserialize_32"
    )]
    car: FastGraph,
    #[serde(
        serialize_with = "fast_paths::serialize_32",
        deserialize_with = "fast_paths::deserialize_32"
    )]
    foot: FastGraph,
}

fn encode(points: &[(f64, f64)]) -> Vec<i32> {
    let mut out = Vec::with_capacity(points.len() * 2);
    let (mut plat, mut plon) = (0i32, 0i32);
    for &(lat, lon) in points {
        let (la, lo) = ((lat * SCALE).round() as i32, (lon * SCALE).round() as i32);
        out.push(la.wrapping_sub(plat));
        out.push(lo.wrapping_sub(plon));
        (plat, plon) = (la, lo);
    }
    out
}

fn decode(v: &[i32]) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(v.len() / 2);
    let (mut la, mut lo) = (0i32, 0i32);
    for [dla, dlo] in v.as_chunks::<2>().0 {
        la = la.wrapping_add(*dla);
        lo = lo.wrapping_add(*dlo);
        out.push((la as f64 / SCALE, lo as f64 / SCALE));
    }
    out
}

// ---------- distances ----------

fn haversine_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let r = 6_371_008.8;
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let dla = la2 - la1;
    let dlo = (b.1 - a.1).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

fn poly_len(coords: &[(f64, f64)]) -> f64 {
    coords.windows(2).map(|w| haversine_m(w[0], w[1])).sum()
}

/// Bearing in degrees (0 = north, clockwise) from `a` to `b`.
fn bearing(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let dlo = (b.1 - a.1).to_radians();
    let y = dlo.sin() * la2.cos();
    let x = la1.cos() * la2.sin() - la1.sin() * la2.cos() * dlo.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

// ---------- builder ----------

struct BuildWay {
    acc: Access,
    name: u32,
    nodes: Vec<i64>,
}

/// Counts for the build log and the decision record.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BuildStats {
    pub ways: u64,
    pub skipped_ways: u64,
    pub nodes: u64,
    pub edges: u64,
    pub car_edges: u64,
    pub foot_edges: u64,
    /// Share of the profile's edges in routable networks (see `CAR_MAIN`).
    pub car_main_share: f64,
    pub foot_main_share: f64,
    pub prepare_secs: f64,
    pub bytes: u64,
}

/// Collects OSM ways, then splits them at junctions and prepares both hierarchies.
pub struct RoadBuilder {
    ways: Vec<BuildWay>,
    coords: HashMap<i64, (f64, f64)>,
    uses: HashMap<i64, u32>,
    names: Vec<String>,
    name_ids: HashMap<String, u32>,
    skipped: u64,
}

impl Default for RoadBuilder {
    fn default() -> Self {
        Self::new()
    }
}

struct UnionFind(Vec<u32>);

impl UnionFind {
    fn new(n: usize) -> Self {
        Self((0..n as u32).collect())
    }
    fn find(&mut self, mut x: u32) -> u32 {
        while self.0[x as usize] != x {
            let p = self.0[self.0[x as usize] as usize];
            self.0[x as usize] = p;
            x = p;
        }
        x
    }
    fn union(&mut self, a: u32, b: u32) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.0[ra as usize] = rb;
        }
    }
}

impl RoadBuilder {
    pub fn new() -> Self {
        Self {
            ways: Vec::new(),
            coords: HashMap::new(),
            uses: HashMap::new(),
            names: vec![String::new()],
            name_ids: HashMap::from([(String::new(), 0)]),
            skipped: 0,
        }
    }

    /// Add one OSM way: its tags and its nodes as (id, lat, lon). Returns false when
    /// the way is not part of the graph.
    pub fn add_way(&mut self, tags: &[(String, String)], nodes: &[(i64, f64, f64)]) -> bool {
        let tag = |k: &str| tags.iter().find(|(tk, _)| tk == k).map(|(_, v)| v.as_str());
        let Some(acc) = access(tag) else {
            return false;
        };
        let mut ids: Vec<i64> = Vec::with_capacity(nodes.len());
        for &(id, lat, lon) in nodes {
            if ids.last() == Some(&id) {
                continue;
            }
            self.coords.entry(id).or_insert((lat, lon));
            ids.push(id);
        }
        if ids.len() < 2 {
            self.skipped += 1;
            return false;
        }
        for id in &ids {
            *self.uses.entry(*id).or_default() += 1;
        }
        // Ends are always junctions.
        *self.uses.entry(ids[0]).or_default() += 1;
        *self.uses.entry(*ids.last().unwrap()).or_default() += 1;
        // A closed way also splits in the middle, so no edge is a loop.
        if ids[0] == *ids.last().unwrap() && ids.len() > 2 {
            *self.uses.entry(ids[ids.len() / 2]).or_default() += 2;
        }
        let label = way_label(tag);
        let next = self.names.len() as u32;
        let name = *self.name_ids.entry(label.clone()).or_insert_with(|| {
            self.names.push(label);
            next
        });
        self.ways.push(BuildWay {
            acc,
            name,
            nodes: ids,
        });
        true
    }

    /// Split, prepare, and serialize. `bounds` is `[west, south, east, north]`.
    pub fn finish(self, bounds: [f64; 4], built: &str) -> anyhow::Result<(Vec<u8>, BuildStats)> {
        let mut stats = BuildStats {
            ways: self.ways.len() as u64,
            skipped_ways: self.skipped,
            ..Default::default()
        };
        let mut index: HashMap<i64, u32> = HashMap::new();
        let mut nodes: Vec<(f64, f64)> = Vec::new();
        let mut node_id = |osm: i64, coords: &HashMap<i64, (f64, f64)>| -> u32 {
            *index.entry(osm).or_insert_with(|| {
                nodes.push(coords[&osm]);
                (nodes.len() - 1) as u32
            })
        };
        let mut edges: Vec<EdgeRec> = Vec::new();
        let mut geom: Vec<(f64, f64)> = Vec::new();
        for w in &self.ways {
            let mut start = node_id(w.nodes[0], &self.coords);
            let mut interior: Vec<(f64, f64)> = Vec::new();
            let mut poly = vec![self.coords[&w.nodes[0]]];
            for &osm in &w.nodes[1..] {
                let c = self.coords[&osm];
                poly.push(c);
                if self.uses.get(&osm).copied().unwrap_or(0) < 2 {
                    interior.push(c);
                    continue;
                }
                let end = node_id(osm, &self.coords);
                if end != start {
                    let len = poly_len(&poly);
                    let ds = |kmh: f64| ((len / (kmh / 3.6)) * 10.0).round().max(1.0) as u32;
                    let mut flags = 0;
                    let mut car_ds = 0;
                    if let Some((kmh, fwd, bwd)) = w.acc.car {
                        car_ds = ds(kmh);
                        if fwd {
                            flags |= CAR_FWD;
                        }
                        if bwd {
                            flags |= CAR_BWD;
                        }
                    }
                    let mut foot_ds = 0;
                    if let Some(kmh) = w.acc.foot {
                        foot_ds = ds(kmh);
                        flags |= FOOT;
                    }
                    edges.push(EdgeRec {
                        a: start,
                        b: end,
                        len_dm: (len * 10.0).round() as u32,
                        car_ds,
                        foot_ds,
                        name: w.name,
                        geom: geom.len() as u32,
                        ngeom: interior.len() as u32,
                        class: w.acc.class,
                        flags,
                    });
                    geom.extend_from_slice(&interior);
                }
                interior.clear();
                poly = vec![c];
                start = end;
            }
        }
        let n = nodes.len();
        stats.nodes = n as u64;
        stats.edges = edges.len() as u64;

        // Routable networks per profile (ignoring direction): the largest, and any
        // other big enough (an island with its own roads).
        for (mask, main) in [(CAR_FWD | CAR_BWD, CAR_MAIN), (FOOT, FOOT_MAIN)] {
            let mut uf = UnionFind::new(n);
            for e in edges.iter().filter(|e| e.flags & mask != 0) {
                uf.union(e.a, e.b);
            }
            let mut size: HashMap<u32, u64> = HashMap::new();
            for e in edges.iter().filter(|e| e.flags & mask != 0) {
                *size.entry(uf.find(e.a)).or_default() += 1;
            }
            let Some((&root, _)) = size.iter().max_by_key(|(_, c)| **c) else {
                continue;
            };
            let total: u64 = size.values().sum();
            let routable: std::collections::HashSet<u32> = size
                .iter()
                .filter(|&(&r, &c)| {
                    r == root
                        || (c >= MIN_NETWORK_EDGES && c as f64 >= MIN_NETWORK_SHARE * total as f64)
                })
                .map(|(&r, _)| r)
                .collect();
            let mut kept = 0u64;
            for e in edges.iter_mut().filter(|e| e.flags & mask != 0) {
                if routable.contains(&uf.find(e.a)) {
                    e.flags |= main;
                    kept += 1;
                }
            }
            let share = kept as f64 / total.max(1) as f64;
            if main == CAR_MAIN {
                stats.car_main_share = share;
            } else {
                stats.foot_main_share = share;
            }
        }

        let started = std::time::Instant::now();
        let mut car = InputGraph::new();
        let mut foot = InputGraph::new();
        for e in &edges {
            let (a, b) = (e.a as usize, e.b as usize);
            if e.flags & CAR_FWD != 0 {
                car.add_edge(a, b, e.car_ds as usize);
            }
            if e.flags & CAR_BWD != 0 {
                car.add_edge(b, a, e.car_ds as usize);
            }
            if e.flags & (CAR_FWD | CAR_BWD) != 0 {
                stats.car_edges += 1;
            }
            if e.flags & FOOT != 0 {
                foot.add_edge_bidir(a, b, e.foot_ds as usize);
                stats.foot_edges += 1;
            }
        }
        car.freeze();
        foot.freeze();
        let prepare = |g: &InputGraph| {
            if g.get_num_nodes() == 0 {
                FastGraph::new(0)
            } else {
                fast_paths::prepare(g)
            }
        };
        let car = prepare(&car);
        let foot = prepare(&foot);
        stats.prepare_secs = started.elapsed().as_secs_f64();

        let body = FileBody {
            version: FORMAT_VERSION,
            built: built.to_string(),
            bounds,
            names: self.names,
            nodes: encode(&nodes),
            edges,
            geom: encode(&geom),
            car,
            foot,
        };
        let raw = postcard::to_stdvec(&body).context("serialize the road graph")?;
        let mut gz = flate2::write::GzEncoder::new(MAGIC.to_vec(), flate2::Compression::best());
        gz.write_all(&raw)?;
        let out = gz.finish()?;
        stats.bytes = out.len() as u64;
        Ok((out, stats))
    }
}

/// Cheap check when the maps folder is scanned: the file starts with [`MAGIC`].
pub fn check_header(path: &Path) -> anyhow::Result<()> {
    let mut head = [0u8; 8];
    std::fs::File::open(path)?
        .read_exact(&mut head)
        .context("too short")?;
    if &head != MAGIC {
        bail!("not a Prep Stick roads file");
    }
    Ok(())
}

// ---------- runtime graph ----------

/// Where a point meets the road network.
#[derive(Debug, Clone, Copy)]
struct Snap {
    edge: u32,
    /// Fraction of the edge from its `a` end.
    frac: f64,
    lat: f64,
    lon: f64,
    dist_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapped {
    pub lat: f64,
    pub lon: f64,
    /// Straight-line distance from the asked point to the road.
    pub dist_m: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Step {
    pub instruction: String,
    /// Street label ("" for the arrival step).
    pub road: String,
    /// `depart`, `turn`, `continue`, `ramp`, or `arrive`.
    pub maneuver: &'static str,
    /// `left`, `slight left`, `sharp left`, `right`, ..., `uturn`, or none.
    pub modifier: Option<&'static str>,
    pub distance_m: f64,
    pub time_s: f64,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Route {
    pub profile: Profile,
    pub distance_m: f64,
    pub time_s: f64,
    /// `[lon, lat]` pairs, GeoJSON order.
    pub line: Vec<[f64; 2]>,
    pub steps: Vec<Step>,
    pub start: Snapped,
    pub end: Snapped,
    pub notice: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RouteError {
    StartTooFar,
    EndTooFar,
    NoRoute,
}

impl std::fmt::Display for RouteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::StartTooFar => "The start is more than 3 km from any road on the map.",
            Self::EndTooFar => "The destination is more than 3 km from any road on the map.",
            Self::NoRoute => "No route found between these points on the offline road map.",
        })
    }
}

struct Grid {
    w: f64,
    s: f64,
    nx: i64,
    ny: i64,
    start: Vec<u32>,
    items: Vec<u32>,
}

pub struct RoadGraph {
    pub built: String,
    pub bounds: [f64; 4],
    names: Vec<String>,
    nodes: Vec<(f64, f64)>,
    edges: Vec<EdgeRec>,
    geom: Vec<(f64, f64)>,
    car: FastGraph,
    foot: FastGraph,
    adj_start: Vec<u32>,
    adj: Vec<u32>,
    grid: Grid,
    car_calc: Mutex<PathCalculator>,
    foot_calc: Mutex<PathCalculator>,
}

impl std::fmt::Debug for RoadGraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoadGraph")
            .field("built", &self.built)
            .field("bounds", &self.bounds)
            .field("nodes", &self.nodes.len())
            .field("edges", &self.edges.len())
            .finish()
    }
}

/// A route piece along one edge.
struct Piece {
    edge: u32,
    coords: Vec<(f64, f64)>,
    len_m: f64,
    time_s: f64,
}

impl RoadGraph {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> anyhow::Result<Self> {
        let Some(rest) = bytes.strip_prefix(MAGIC.as_slice()) else {
            bail!("not a Prep Stick roads file");
        };
        let mut raw = Vec::with_capacity(rest.len() * 2);
        flate2::read::GzDecoder::new(rest)
            .read_to_end(&mut raw)
            .context("damaged roads file")?;
        let body: FileBody = postcard::from_bytes(&raw).context("damaged roads file")?;
        drop(raw);
        if body.version != FORMAT_VERSION {
            bail!("roads file version {} is not supported", body.version);
        }
        let nodes = decode(&body.nodes);
        let geom = decode(&body.geom);
        for e in &body.edges {
            if e.a as usize >= nodes.len()
                || e.b as usize >= nodes.len()
                || (e.geom + e.ngeom) as usize > geom.len()
                || e.name as usize >= body.names.len()
            {
                bail!("damaged roads file: edge out of range");
            }
        }
        // Adjacency (CSR): edges touching each node.
        let mut deg = vec![0u32; nodes.len() + 1];
        for e in &body.edges {
            deg[e.a as usize] += 1;
            deg[e.b as usize] += 1;
        }
        let mut adj_start = vec![0u32; nodes.len() + 1];
        for i in 0..nodes.len() {
            adj_start[i + 1] = adj_start[i] + deg[i];
        }
        let mut fill = adj_start.clone();
        let mut adj = vec![0u32; adj_start[nodes.len()] as usize];
        for (i, e) in body.edges.iter().enumerate() {
            for n in [e.a, e.b] {
                adj[fill[n as usize] as usize] = i as u32;
                fill[n as usize] += 1;
            }
        }
        let car_calc = Mutex::new(PathCalculator::new(body.car.get_num_nodes()));
        let foot_calc = Mutex::new(PathCalculator::new(body.foot.get_num_nodes()));
        let mut g = Self {
            built: body.built,
            bounds: body.bounds,
            names: body.names,
            nodes,
            edges: body.edges,
            geom,
            car: body.car,
            foot: body.foot,
            adj_start,
            adj,
            grid: Grid {
                w: 0.0,
                s: 0.0,
                nx: 0,
                ny: 0,
                start: vec![0],
                items: Vec::new(),
            },
            car_calc,
            foot_calc,
        };
        g.build_grid();
        Ok(g)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    fn build_grid(&mut self) {
        let (mut w, mut s, mut e, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(lat, lon) in &self.nodes {
            w = w.min(lon);
            e = e.max(lon);
            s = s.min(lat);
            n = n.max(lat);
        }
        if self.nodes.is_empty() {
            return;
        }
        let nx = ((e - w) / CELL_DEG).floor() as i64 + 1;
        let ny = ((n - s) / CELL_DEG).floor() as i64 + 1;
        let cell = |lat: f64, lon: f64| {
            (
                (((lon - w) / CELL_DEG).floor() as i64).clamp(0, nx - 1),
                (((lat - s) / CELL_DEG).floor() as i64).clamp(0, ny - 1),
            )
        };
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        for i in 0..self.edges.len() {
            let coords = self.edge_coords(i as u32);
            for seg in coords.windows(2) {
                let (x0, y0) = cell(seg[0].0, seg[0].1);
                let (x1, y1) = cell(seg[1].0, seg[1].1);
                for x in x0.min(x1)..=x0.max(x1) {
                    for y in y0.min(y1)..=y0.max(y1) {
                        pairs.push(((y * nx + x) as u32, i as u32));
                    }
                }
            }
        }
        pairs.sort_unstable();
        pairs.dedup();
        let cells = (nx * ny) as usize;
        let mut start = vec![0u32; cells + 1];
        for &(c, _) in &pairs {
            start[c as usize + 1] += 1;
        }
        for i in 0..cells {
            start[i + 1] += start[i];
        }
        self.grid = Grid {
            w,
            s,
            nx,
            ny,
            start,
            items: pairs.into_iter().map(|(_, e)| e).collect(),
        };
    }

    /// Full polyline of an edge, `a` to `b`, as (lat, lon).
    fn edge_coords(&self, e: u32) -> Vec<(f64, f64)> {
        let r = &self.edges[e as usize];
        let mut v = Vec::with_capacity(r.ngeom as usize + 2);
        v.push(self.nodes[r.a as usize]);
        v.extend_from_slice(&self.geom[r.geom as usize..(r.geom + r.ngeom) as usize]);
        v.push(self.nodes[r.b as usize]);
        v
    }

    fn usable(&self, e: &EdgeRec, p: Profile) -> bool {
        match p {
            Profile::Car => e.flags & CAR_MAIN != 0,
            Profile::Foot => e.flags & FOOT_MAIN != 0,
        }
    }

    /// Can `p` travel the edge from `a` to `b` (`forward`) or `b` to `a`?
    fn allowed(e: &EdgeRec, p: Profile, forward: bool) -> bool {
        match p {
            Profile::Car => e.flags & if forward { CAR_FWD } else { CAR_BWD } != 0,
            Profile::Foot => e.flags & FOOT != 0,
        }
    }

    fn weight(e: &EdgeRec, p: Profile) -> u32 {
        match p {
            Profile::Car => e.car_ds,
            Profile::Foot => e.foot_ds,
        }
    }

    fn snap(&self, lat: f64, lon: f64, p: Profile) -> Option<Snap> {
        let g = &self.grid;
        if g.items.is_empty() {
            return None;
        }
        let kx = M_PER_DEG_LON_EQ * lat.to_radians().cos();
        let ky = M_PER_DEG_LAT;
        let cell_m = (CELL_DEG * kx).min(CELL_DEG * ky);
        let cx = ((lon - g.w) / CELL_DEG).floor() as i64;
        let cy = ((lat - g.s) / CELL_DEG).floor() as i64;
        let max_r = (MAX_SNAP_M / cell_m).ceil() as i64 + 1;
        let mut best: Option<Snap> = None;
        let mut seen: Vec<u32> = Vec::new();
        for r in 0..=max_r {
            if best.is_some_and(|b| b.dist_m <= (r - 1).max(0) as f64 * cell_m) {
                break;
            }
            for y in (cy - r)..=(cy + r) {
                for x in (cx - r)..=(cx + r) {
                    if (y - cy).abs() != r && (x - cx).abs() != r {
                        continue;
                    }
                    if x < 0 || y < 0 || x >= g.nx || y >= g.ny {
                        continue;
                    }
                    let c = (y * g.nx + x) as usize;
                    for &e in &g.items[g.start[c] as usize..g.start[c + 1] as usize] {
                        if !self.usable(&self.edges[e as usize], p) || seen.contains(&e) {
                            continue;
                        }
                        seen.push(e);
                        if let Some(s) = self.project(e, lat, lon, kx, ky)
                            && best.is_none_or(|b| s.dist_m < b.dist_m)
                        {
                            best = Some(s);
                        }
                    }
                }
            }
            if seen.len() > 4096 {
                seen.clear();
            }
        }
        best.filter(|b| b.dist_m <= MAX_SNAP_M)
    }

    /// Nearest point on edge `e` to (lat, lon), in a local flat projection.
    fn project(&self, e: u32, lat: f64, lon: f64, kx: f64, ky: f64) -> Option<Snap> {
        let coords = self.edge_coords(e);
        let xy = |c: (f64, f64)| (c.1 * kx, c.0 * ky);
        let p = xy((lat, lon));
        let total: f64 = coords
            .windows(2)
            .map(|w| {
                let (a, b) = (xy(w[0]), xy(w[1]));
                ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
            })
            .sum();
        let mut along = 0.0;
        let mut best: Option<(f64, f64, (f64, f64))> = None; // dist, pos, point
        for w in coords.windows(2) {
            let (a, b) = (xy(w[0]), xy(w[1]));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 {
                (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let q = (a.0 + t * dx, a.1 + t * dy);
            let d = ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt();
            let seg = l2.sqrt();
            if best.is_none_or(|b| d < b.0) {
                let pt = (
                    w[0].0 + t * (w[1].0 - w[0].0),
                    w[0].1 + t * (w[1].1 - w[0].1),
                );
                best = Some((d, along + t * seg, pt));
            }
            along += seg;
        }
        let (dist_m, pos, pt) = best?;
        Some(Snap {
            edge: e,
            frac: if total > 0.0 { pos / total } else { 0.0 },
            lat: pt.0,
            lon: pt.1,
            dist_m,
        })
    }

    /// Part of edge `e` between fractions `f0` and `f1` (either order), as (lat, lon).
    fn sub(&self, e: u32, f0: f64, f1: f64) -> Vec<(f64, f64)> {
        let coords = self.edge_coords(e);
        let lens: Vec<f64> = coords.windows(2).map(|w| haversine_m(w[0], w[1])).collect();
        let total: f64 = lens.iter().sum();
        let at = |f: f64| -> (f64, f64) {
            let target = f.clamp(0.0, 1.0) * total;
            let mut acc = 0.0;
            for (i, l) in lens.iter().enumerate() {
                if acc + l >= target {
                    let t = if *l > 0.0 { (target - acc) / l } else { 0.0 };
                    let (a, b) = (coords[i], coords[i + 1]);
                    return (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
                }
                acc += l;
            }
            *coords.last().unwrap()
        };
        let (lo, hi) = (f0.min(f1), f0.max(f1));
        let mut out = vec![at(lo)];
        let mut acc = 0.0;
        for (i, l) in lens.iter().enumerate() {
            acc += l;
            let f = if total > 0.0 { acc / total } else { 1.0 };
            if f > lo && f < hi && i + 1 < coords.len() - 1 {
                out.push(coords[i + 1]);
            }
        }
        out.push(at(hi));
        if f0 > f1 {
            out.reverse();
        }
        out
    }

    fn piece(&self, e: u32, f0: f64, f1: f64, p: Profile) -> Piece {
        let coords = self.sub(e, f0, f1);
        let r = &self.edges[e as usize];
        let len_m = poly_len(&coords);
        let full = r.len_dm as f64 / 10.0;
        let share = if full > 0.0 {
            (len_m / full).min(1.0)
        } else {
            0.0
        };
        Piece {
            edge: e,
            coords,
            len_m,
            time_s: Self::weight(r, p) as f64 / 10.0 * share,
        }
    }

    /// Cheapest edge from `u` to `v` for profile `p`, and whether it runs a to b.
    fn link(&self, u: u32, v: u32, p: Profile) -> Option<(u32, bool)> {
        let mut best: Option<(u32, bool, u32)> = None;
        for &e in
            &self.adj[self.adj_start[u as usize] as usize..self.adj_start[u as usize + 1] as usize]
        {
            let r = &self.edges[e as usize];
            let forward = r.a == u && r.b == v;
            let backward = r.b == u && r.a == v;
            if !(forward && Self::allowed(r, p, true) || backward && Self::allowed(r, p, false)) {
                continue;
            }
            let w = Self::weight(r, p);
            if w > 0 && best.is_none_or(|b| w < b.2) {
                best = Some((e, forward, w));
            }
        }
        best.map(|(e, f, _)| (e, f))
    }

    /// Route from one (lat, lon) to another.
    pub fn route(&self, from: (f64, f64), to: (f64, f64), p: Profile) -> Result<Route, RouteError> {
        let s = self
            .snap(from.0, from.1, p)
            .ok_or(RouteError::StartTooFar)?;
        let t = self.snap(to.0, to.1, p).ok_or(RouteError::EndTooFar)?;
        let (es, et) = (self.edges[s.edge as usize], self.edges[t.edge as usize]);
        let (ws, wt) = (Self::weight(&es, p) as f64, Self::weight(&et, p) as f64);
        let graph = match p {
            Profile::Car => &self.car,
            Profile::Foot => &self.foot,
        };
        let n = graph.get_num_nodes();
        let mut sources = Vec::new();
        if Self::allowed(&es, p, true) {
            sources.push((es.b as usize, (ws * (1.0 - s.frac)).round() as usize));
        }
        if Self::allowed(&es, p, false) {
            sources.push((es.a as usize, (ws * s.frac).round() as usize));
        }
        let mut targets = Vec::new();
        if Self::allowed(&et, p, true) {
            targets.push((et.a as usize, (wt * t.frac).round() as usize));
        }
        if Self::allowed(&et, p, false) {
            targets.push((et.b as usize, (wt * (1.0 - t.frac)).round() as usize));
        }
        sources.retain(|(v, _)| *v < n);
        targets.retain(|(v, _)| *v < n);

        // Both points on the same edge: maybe just ride along it.
        let direct = (s.edge == t.edge)
            .then(|| {
                let forward = t.frac >= s.frac;
                Self::allowed(&es, p, forward).then(|| (ws * (t.frac - s.frac).abs()).round())
            })
            .flatten();
        let ch = if sources.is_empty() || targets.is_empty() {
            None
        } else {
            let calc = match p {
                Profile::Car => &self.car_calc,
                Profile::Foot => &self.foot_calc,
            };
            let mut calc = calc.lock().unwrap_or_else(|e| e.into_inner());
            calc.calc_path_multiple_sources_and_targets(graph, sources, targets)
        };

        let pieces: Vec<Piece> = match (direct, ch) {
            (Some(d), ch) if ch.as_ref().is_none_or(|c| d <= c.get_weight() as f64) => {
                vec![self.piece(s.edge, s.frac, t.frac, p)]
            }
            (_, Some(path)) => {
                let nodes = path.get_nodes();
                let (first, last) = (nodes[0] as u32, *nodes.last().unwrap() as u32);
                let mut v =
                    vec![self.piece(s.edge, s.frac, if first == es.b { 1.0 } else { 0.0 }, p)];
                for w in nodes.windows(2) {
                    let (e, forward) = self
                        .link(w[0] as u32, w[1] as u32, p)
                        .ok_or(RouteError::NoRoute)?;
                    v.push(if forward {
                        self.piece(e, 0.0, 1.0, p)
                    } else {
                        self.piece(e, 1.0, 0.0, p)
                    });
                }
                v.push(self.piece(t.edge, if last == et.a { 0.0 } else { 1.0 }, t.frac, p));
                v
            }
            _ => return Err(RouteError::NoRoute),
        };

        let mut line: Vec<[f64; 2]> = Vec::new();
        for pc in &pieces {
            for &(lat, lon) in &pc.coords {
                let pt = [lon, lat];
                if line
                    .last()
                    .is_none_or(|l| (l[0] - pt[0]).abs() > 1e-9 || (l[1] - pt[1]).abs() > 1e-9)
                {
                    line.push(pt);
                }
            }
        }
        let distance_m: f64 = pieces.iter().map(|p| p.len_m).sum();
        let time_s: f64 = pieces.iter().map(|p| p.time_s).sum();
        let steps = self.steps(&pieces, t.dist_m);
        Ok(Route {
            profile: p,
            distance_m,
            time_s,
            line,
            steps,
            start: Snapped {
                lat: s.lat,
                lon: s.lon,
                dist_m: s.dist_m,
            },
            end: Snapped {
                lat: t.lat,
                lon: t.lon,
                dist_m: t.dist_m,
            },
            notice: NOTICE,
        })
    }

    /// Street label for an edge, or a plain description when it has no name.
    fn road_label(&self, e: &EdgeRec) -> String {
        let name = &self.names[e.name as usize];
        if !name.is_empty() {
            return name.clone();
        }
        match class_name(e.class) {
            c if c.ends_with("_link") => "the ramp".into(),
            "track" => "a track".into(),
            "path" | "bridleway" => "a trail".into(),
            "footway" | "pedestrian" => "a footpath".into(),
            "steps" => "the steps".into(),
            "cycleway" => "a bike path".into(),
            "service" => "a service road".into(),
            _ => "an unnamed road".into(),
        }
    }

    fn steps(&self, pieces: &[Piece], end_off_m: f64) -> Vec<Step> {
        struct Group {
            label: String,
            link: bool,
            coords: Vec<(f64, f64)>,
            len: f64,
            time: f64,
        }
        let mut groups: Vec<Group> = Vec::new();
        for pc in pieces
            .iter()
            .filter(|p| p.coords.len() >= 2 && p.len_m > 0.05)
        {
            let r = &self.edges[pc.edge as usize];
            let label = self.road_label(r);
            let link = class_name(r.class).ends_with("_link");
            match groups.last_mut() {
                Some(g) if same_road(&g.label, &label) => {
                    g.coords.extend_from_slice(&pc.coords[1..]);
                    g.len += pc.len_m;
                    g.time += pc.time_s;
                }
                _ => groups.push(Group {
                    label,
                    link,
                    coords: pc.coords.clone(),
                    len: pc.len_m,
                    time: pc.time_s,
                }),
            }
        }
        // A short stretch between two pieces of the same road (a jog through a
        // junction) is not its own step.
        let mut i = 1;
        while i + 1 < groups.len() {
            if groups[i].len < 25.0 && same_road(&groups[i - 1].label, &groups[i + 1].label) {
                let mid = groups.remove(i);
                let next = groups.remove(i);
                let g = &mut groups[i - 1];
                g.coords.extend_from_slice(&mid.coords[1..]);
                g.coords.extend_from_slice(&next.coords[1..]);
                g.len += mid.len + next.len;
                g.time += mid.time + next.time;
            } else {
                i += 1;
            }
        }

        // Bearing near the start and near the end of a line, about 20 m in.
        let start_bearing = |c: &[(f64, f64)]| {
            let mut acc = 0.0;
            for w in c.windows(2) {
                acc += haversine_m(w[0], w[1]);
                if acc >= 20.0 {
                    return bearing(c[0], w[1]);
                }
            }
            bearing(c[0], *c.last().unwrap())
        };
        let end_bearing = |c: &[(f64, f64)]| {
            let last = *c.last().unwrap();
            let mut acc = 0.0;
            for w in c.windows(2).rev() {
                acc += haversine_m(w[0], w[1]);
                if acc >= 20.0 {
                    return bearing(w[0], last);
                }
            }
            bearing(c[0], last)
        };

        let mut steps = Vec::new();
        for (i, g) in groups.iter().enumerate() {
            let (lat, lon) = g.coords[0];
            if i == 0 {
                steps.push(Step {
                    instruction: format!(
                        "Head {} on {}",
                        compass(start_bearing(&g.coords)),
                        g.label
                    ),
                    road: g.label.clone(),
                    maneuver: "depart",
                    modifier: None,
                    distance_m: g.len,
                    time_s: g.time,
                    lat,
                    lon,
                });
                continue;
            }
            let prev = &groups[i - 1];
            let turn =
                (start_bearing(&g.coords) - end_bearing(&prev.coords) + 540.0) % 360.0 - 180.0;
            let modifier = turn_modifier(turn);
            let (maneuver, instruction) = if g.link {
                (
                    "ramp",
                    match modifier {
                        Some(m) if m.contains("left") => "Take the ramp on the left".to_string(),
                        Some(m) if m.contains("right") => "Take the ramp on the right".to_string(),
                        _ => "Take the ramp".to_string(),
                    },
                )
            } else {
                match modifier {
                    None => ("continue", format!("Continue onto {}", g.label)),
                    Some("uturn") => ("turn", format!("Make a U-turn onto {}", g.label)),
                    Some(m) => (
                        "turn",
                        format!("{} onto {}", capitalize(&format!("turn {m}")), g.label),
                    ),
                }
            };
            let instruction = instruction
                .replace("Turn slight", "Slight")
                .replace("Turn sharp", "Sharp");
            steps.push(Step {
                instruction,
                road: g.label.clone(),
                maneuver,
                modifier,
                distance_m: g.len,
                time_s: g.time,
                lat,
                lon,
            });
        }
        if let Some(g) = groups.last() {
            let (lat, lon) = *g.coords.last().unwrap();
            let instruction = if end_off_m >= 30.0 {
                format!(
                    "Arrive at the nearest road point. The destination is about {} away from the road.",
                    format_distance(end_off_m)
                )
            } else {
                "Arrive at your destination".to_string()
            };
            steps.push(Step {
                instruction,
                road: String::new(),
                maneuver: "arrive",
                modifier: None,
                distance_m: 0.0,
                time_s: 0.0,
                lat,
                lon,
            });
        }
        steps
    }
}

/// Two street labels name the same road: the same name with different route
/// numbers ("Billy Graham Freeway (I 240)" and "Billy Graham Freeway (I 240, US 70)"),
/// or route numbers that start the same ("I 26, US 19" and "I 26, US 19, US 25").
/// Unnamed descriptions ("a trail") only match themselves.
pub fn same_road(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let base = |s: &str| s.split(" (").next().unwrap_or(s).trim().to_string();
    let first_ref = |s: &str| {
        let r = s
            .rsplit_once(" (")
            .map(|(_, r)| r.trim_end_matches(')'))
            .unwrap_or(s);
        r.split(", ").next().unwrap_or(r).trim().to_string()
    };
    let unnamed = |s: &str| s.starts_with("a ") || s.starts_with("an ") || s.starts_with("the ");
    if a.is_empty() || b.is_empty() || unnamed(a) || unnamed(b) {
        return false;
    }
    let (ba, bb) = (base(a), base(b));
    if looks_like_ref(&ba) && looks_like_ref(&bb) {
        // Route numbers only: compare the first one.
        first_ref(&ba) == first_ref(&bb)
    } else {
        ba == bb
    }
}

/// "I 26", "US 19, US 23", "NC 9": letters then a number.
fn looks_like_ref(s: &str) -> bool {
    let first = s.split(", ").next().unwrap_or(s);
    let mut parts = first.split_whitespace();
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(a), Some(n), None) if a.chars().all(|c| c.is_ascii_uppercase()) && n.chars().next().is_some_and(|c| c.is_ascii_digit())
    )
}

/// Turn angle (degrees, right positive) to a modifier; `None` is straight on.
fn turn_modifier(angle: f64) -> Option<&'static str> {
    let a = angle.abs();
    let side = if angle >= 0.0 { "right" } else { "left" };
    Some(match a {
        a if a < 25.0 => return None,
        a if a < 60.0 => {
            if side == "right" {
                "slight right"
            } else {
                "slight left"
            }
        }
        a if a < 140.0 => side,
        a if a < 170.0 => {
            if side == "right" {
                "sharp right"
            } else {
                "sharp left"
            }
        }
        _ => "uturn",
    })
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// "0.4 mi (0.6 km)", or feet and metres when short.
pub fn format_distance(m: f64) -> String {
    let mi = m / 1609.344;
    if mi < 0.1 {
        format!(
            "{} ft ({} m)",
            (m * 3.28084 / 10.0).round() * 10.0,
            m.round()
        )
    } else {
        format!("{mi:.1} mi ({:.1} km)", m / 1000.0)
    }
}

/// "about 25 min", "about 1 h 10 min".
pub fn format_duration(s: f64) -> String {
    let min = (s / 60.0).round().max(1.0) as u64;
    if min < 60 {
        format!("about {min} min")
    } else {
        format!("about {} h {} min", min / 60, min % 60)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn tags(kv: &[(&str, &str)]) -> Vec<(String, String)> {
        kv.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    /// A small grid town. Streets run east-west (Main at lat 35.60, Oak at 35.61) and
    /// north-south (First at lon -82.55, Second at -82.54, Third at -82.53).
    /// Second Street is one way northbound. A footpath cuts diagonally from
    /// (35.60, -82.53) to (35.61, -82.55). A separate island road sits far east.
    pub(crate) fn town() -> RoadGraph {
        RoadGraph::from_bytes(&town_bytes()).unwrap()
    }

    pub(crate) fn town_bytes() -> Vec<u8> {
        let mut b = RoadBuilder::new();
        let lat = [35.60, 35.61];
        let lon = [-82.55, -82.54, -82.53];
        let id = |r: usize, c: usize| (r * 10 + c + 1) as i64;
        let node = |r: usize, c: usize| (id(r, c), lat[r], lon[c]);
        // Main and Oak, each through three columns.
        for (r, name) in [(0, "Main Street"), (1, "Oak Avenue")] {
            b.add_way(
                &tags(&[("highway", "residential"), ("name", name)]),
                &[node(r, 0), node(r, 1), node(r, 2)],
            );
        }
        b.add_way(
            &tags(&[("highway", "residential"), ("name", "First Street")]),
            &[node(0, 0), (100, 35.605, -82.55), node(1, 0)],
        );
        b.add_way(
            &tags(&[
                ("highway", "residential"),
                ("name", "Second Street"),
                ("oneway", "yes"),
            ]),
            &[node(0, 1), node(1, 1)],
        );
        b.add_way(
            &tags(&[
                ("highway", "secondary"),
                ("name", "Third Street"),
                ("ref", "NC 9"),
            ]),
            &[node(0, 2), node(1, 2)],
        );
        b.add_way(
            &tags(&[("highway", "footway")]),
            &[node(0, 2), (101, 35.605, -82.54), node(1, 0)],
        );
        b.add_way(
            &tags(&[("highway", "residential"), ("name", "Island Road")]),
            &[(200, 35.60, -82.40), (201, 35.61, -82.40)],
        );
        // Not in the graph.
        assert!(!b.add_way(
            &tags(&[("highway", "service"), ("service", "driveway")]),
            &[node(0, 0), (300, 35.6, -82.56)]
        ));
        assert!(!b.add_way(&tags(&[("building", "yes")]), &[node(0, 0), node(0, 1)]));
        let (bytes, stats) = b
            .finish([-82.6, 35.55, -82.35, 35.65], "2026-11-14")
            .unwrap();
        assert_eq!(stats.ways, 7);
        assert!(
            stats.car_main_share < 1.0,
            "the island is not the main network"
        );
        bytes
    }

    /// A road chain of `n` edges eastward from (lat, lon), node ids from `id0`.
    fn chain(b: &mut RoadBuilder, id0: i64, lat: f64, lon: f64, n: usize) {
        let node = |i: usize| (id0 + i as i64, lat, lon + i as f64 * 0.001);
        for i in 0..n {
            b.add_way(
                &tags(&[("highway", "residential")]),
                &[node(i), node(i + 1)],
            );
        }
    }

    #[test]
    fn big_island_networks_are_routable_and_tiny_ones_are_not() {
        let mut b = RoadBuilder::new();
        chain(&mut b, 1, -41.0, 174.0, 3000); // the largest network
        chain(&mut b, 100_000, -43.5, 172.0, 1500); // a second island
        chain(&mut b, 200_000, -46.9, 168.1, 3); // a few roads on their own
        let (bytes, stats) = b
            .finish([168.0, -47.0, 177.5, -40.9], "2026-11-16")
            .unwrap();
        let share = 4500.0 / 4503.0;
        assert!((stats.car_main_share - share).abs() < 1e-9, "{stats:?}");
        let g = RoadGraph::from_bytes(&bytes).unwrap();
        let r = g
            .route((-43.5, 172.1), (-43.5, 172.5), Profile::Car)
            .unwrap();
        assert!((r.distance_m - 32_250.0).abs() < 500.0, "{}", r.distance_m);
        assert!(matches!(
            g.route((-41.0, 174.5), (-43.5, 172.5), Profile::Car),
            Err(RouteError::NoRoute)
        ));
        assert!(matches!(
            g.route((-46.9, 168.1005), (-46.9, 168.102), Profile::Car),
            Err(RouteError::StartTooFar)
        ));
    }

    #[test]
    fn access_rules() {
        let acc = |kv: &[(&str, &str)]| {
            let t = tags(kv);
            access(|k| t.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str()))
        };
        let a = acc(&[("highway", "motorway")]).unwrap();
        assert_eq!(a.car, Some((105.0, true, false)));
        assert_eq!(a.foot, None);
        let a = acc(&[
            ("highway", "residential"),
            ("oneway", "-1"),
            ("maxspeed", "25 mph"),
        ])
        .unwrap();
        let (kmh, f, b) = a.car.unwrap();
        assert!((kmh - 40.23).abs() < 0.1 && !f && b);
        assert!(acc(&[("highway", "footway")]).unwrap().car.is_none());
        assert!(acc(&[("highway", "residential"), ("access", "private")]).is_none());
        assert!(
            acc(&[("highway", "track"), ("access", "no"), ("foot", "yes")])
                .unwrap()
                .foot
                .is_some()
        );
        assert!(acc(&[("highway", "proposed")]).is_none());
        assert!(acc(&[("highway", "pedestrian"), ("area", "yes")]).is_none());
        let a = acc(&[("highway", "primary"), ("junction", "roundabout")]).unwrap();
        assert!(!a.car.unwrap().2);
        assert_eq!(parse_maxspeed("none"), None);
        assert_eq!(parse_maxspeed("50"), Some(50.0));
    }

    #[test]
    fn labels() {
        let t = tags(&[("name", "Smoky Park Highway"), ("ref", "US 19;US 23")]);
        let tag = |k: &str| t.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
        assert_eq!(way_label(tag), "Smoky Park Highway (US 19, US 23)");
        let t = tags(&[("ref", "I 240")]);
        let tag = |k: &str| t.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
        assert_eq!(way_label(tag), "I 240");
        assert_eq!(format_distance(50.0), "160 ft (50 m)");
        assert_eq!(format_distance(1609.344 * 2.0), "2.0 mi (3.2 km)");
        assert_eq!(format_duration(3900.0), "about 1 h 5 min");
        assert!(same_road(
            "Billy Graham Freeway (I 240)",
            "Billy Graham Freeway (I 240, US 70, US 74A)"
        ));
        assert!(same_road("I 26, US 19, US 23, US 70", "I 26, US 19, US 25"));
        assert!(!same_road("I 26", "I 40"));
        assert!(!same_road("Main Street", "Main Street Extension"));
        assert!(!same_road("I 40", "Billy Graham Freeway (I 240)"));
        assert!(!same_road("a trail", "a footpath"));
        assert!(same_road("a trail", "a trail"));
    }

    #[test]
    fn routes_by_car_with_street_names() {
        let g = town();
        assert_eq!(g.built, "2026-11-14");
        // From First Street near Main to Oak Avenue east end.
        let r = g
            .route((35.6002, -82.5501), (35.6100, -82.5310), Profile::Car)
            .unwrap();
        assert!(
            r.distance_m > 2000.0 && r.distance_m < 3500.0,
            "{}",
            r.distance_m
        );
        assert!(r.time_s > 0.0);
        assert_eq!(r.steps.first().unwrap().maneuver, "depart");
        assert_eq!(r.steps.last().unwrap().maneuver, "arrive");
        let roads: Vec<&str> = r.steps.iter().map(|s| s.road.as_str()).collect();
        assert!(roads.contains(&"Oak Avenue"), "{roads:?}");
        assert!(
            r.steps.iter().any(|s| s.instruction.starts_with("Turn")),
            "{:#?}",
            r.steps
        );
        assert!(r.start.dist_m < 20.0 && r.end.dist_m < 20.0);
        assert_eq!(r.notice, NOTICE);
        let first = r.line.first().unwrap();
        assert!((first[1] - 35.6002).abs() < 0.001);
    }

    #[test]
    fn one_way_streets_hold_for_cars_not_walkers() {
        let g = town();
        // South on Second Street is against the one-way: a car must go round.
        let car = g
            .route((35.6099, -82.5400), (35.6001, -82.5400), Profile::Car)
            .unwrap();
        assert!(
            car.distance_m > 1500.0,
            "car went the wrong way: {}",
            car.distance_m
        );
        let walk = g
            .route((35.6099, -82.5400), (35.6001, -82.5400), Profile::Foot)
            .unwrap();
        assert!(walk.distance_m < 1200.0, "{}", walk.distance_m);
        assert!(walk.time_s > car.time_s);
    }

    #[test]
    fn walkers_use_footpaths() {
        let g = town();
        let walk = g
            .route((35.6001, -82.5301), (35.6099, -82.5499), Profile::Foot)
            .unwrap();
        assert!(
            walk.steps.iter().any(|s| s.road == "a footpath"),
            "{:#?}",
            walk.steps
        );
        let car = g
            .route((35.6001, -82.5301), (35.6099, -82.5499), Profile::Car)
            .unwrap();
        assert!(car.steps.iter().all(|s| s.road != "a footpath"));
        assert!(car.distance_m > walk.distance_m);
    }

    #[test]
    fn same_edge_and_misses() {
        let g = town();
        let r = g
            .route((35.6000, -82.548), (35.6000, -82.542), Profile::Car)
            .unwrap();
        assert!((r.distance_m - 543.0).abs() < 30.0, "{}", r.distance_m);
        assert_eq!(r.steps.len(), 2, "{:#?}", r.steps);
        assert!(
            r.steps[0].instruction.contains("east on Main Street"),
            "{}",
            r.steps[0].instruction
        );
        // Far from every road.
        assert_eq!(
            g.route((36.5, -82.5), (35.6, -82.54), Profile::Car),
            Err(RouteError::StartTooFar)
        );
        assert_eq!(
            g.route((35.6, -82.54), (36.5, -82.5), Profile::Foot),
            Err(RouteError::EndTooFar)
        );
        // The island is not snapped to; the point lands on the main network instead.
        let r = g.route((35.605, -82.40), (35.60, -82.55), Profile::Car);
        assert_eq!(r, Err(RouteError::StartTooFar));
    }

    fn rss_kb() -> u64 {
        let out = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse()
            .unwrap_or(0)
    }

    /// Known routes on the real Asheville graph (`buncombe-nc`):
    /// `PREPSTICK_ROADS=dev-stick/maps/roads-buncombe-nc.bin cargo test --release -p prepstick-maps asheville_routes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn asheville_routes() {
        let Ok(path) = std::env::var("PREPSTICK_ROADS") else {
            return;
        };
        let g = RoadGraph::open(Path::new(&path)).unwrap();
        let roads = |r: &Route| -> Vec<String> { r.steps.iter().map(|s| s.road.clone()).collect() };
        // Black Mountain to Weaverville by car: Interstate 40 then I 240 or I 26.
        let r = g
            .route((35.6179, -82.3212), (35.6970, -82.5607), Profile::Car)
            .unwrap();
        println!(
            "Black Mountain to Weaverville: {:.1} km, {:.0} min",
            r.distance_m / 1000.0,
            r.time_s / 60.0
        );
        for s in &r.steps {
            println!("  {} ({:.0} m)", s.instruction, s.distance_m);
        }
        assert!(
            (30_000.0..45_000.0).contains(&r.distance_m),
            "{}",
            r.distance_m
        );
        assert!(
            (20.0 * 60.0..45.0 * 60.0).contains(&r.time_s),
            "{}",
            r.time_s
        );
        assert!(
            roads(&r).iter().any(|n| n.starts_with("I 40")),
            "{:?}",
            roads(&r)
        );
        // Downtown Asheville to Mission Hospital: Biltmore Avenue.
        let car = g
            .route((35.5951, -82.5515), (35.5776, -82.5490), Profile::Car)
            .unwrap();
        assert!(
            roads(&car).iter().any(|n| n.contains("Biltmore Avenue")),
            "{:?}",
            roads(&car)
        );
        assert!(car.distance_m < 4_000.0, "{}", car.distance_m);
        // Walking is slower but not longer than driving there.
        let walk = g
            .route((35.5951, -82.5515), (35.5776, -82.5490), Profile::Foot)
            .unwrap();
        assert!(walk.time_s > car.time_s * 3.0);
        assert!(walk.distance_m <= car.distance_m * 1.1);
        // Every step starts on the route line, and the line starts at the start.
        let first = r.line[0];
        assert!((first[1] - r.start.lat).abs() < 1e-6 && (first[0] - r.start.lon).abs() < 1e-6);
        // Mount Mitchell: the state park road reaches the summit area.
        assert!(
            g.route((35.7650, -82.2652), (35.5951, -82.5515), Profile::Car)
                .is_ok()
        );
    }

    /// Sizes and query times on a real graph:
    /// `PREPSTICK_ROADS=dev-stick/maps/roads-buncombe-nc.bin cargo test --release -p prepstick-maps bench_real_graph -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_real_graph() {
        let Ok(path) = std::env::var("PREPSTICK_ROADS") else {
            return;
        };
        let bytes = std::fs::read(&path).unwrap();
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(&bytes[MAGIC.len()..])
            .read_to_end(&mut raw)
            .unwrap();
        let body: FileBody = postcard::from_bytes(&raw).unwrap();
        let size = |v: Vec<u8>| v.len() as f64 / 1e6;
        println!(
            "file {:.2} MB gzip, {:.2} MB raw: names {:.2}, nodes {:.2}, edges {:.2}, geometry {:.2}, car CH {:.2}, foot CH {:.2}",
            bytes.len() as f64 / 1e6,
            raw.len() as f64 / 1e6,
            size(postcard::to_stdvec(&body.names).unwrap()),
            size(postcard::to_stdvec(&body.nodes).unwrap()),
            size(postcard::to_stdvec(&body.edges).unwrap()),
            size(postcard::to_stdvec(&body.geom).unwrap()),
            size(postcard::to_stdvec(&fast_paths::FastGraph32::new(&body.car)).unwrap()),
            size(postcard::to_stdvec(&fast_paths::FastGraph32::new(&body.foot)).unwrap()),
        );
        drop(body);
        let before = rss_kb();
        let t = std::time::Instant::now();
        let g = RoadGraph::open(Path::new(&path)).unwrap();
        println!(
            "load {:.0} ms, RSS +{:.0} MB, {} nodes, {} edges",
            t.elapsed().as_secs_f64() * 1000.0,
            (rss_kb().saturating_sub(before)) as f64 / 1024.0,
            g.node_count(),
            g.edge_count()
        );
        let [w, s, e, n] = g.bounds;
        let mut seed: u64 = 42;
        let mut rnd = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for p in [Profile::Car, Profile::Foot] {
            let mut times = Vec::new();
            let (mut ok, mut far, mut none) = (0, 0, 0);
            let mut km = 0.0;
            for _ in 0..1000 {
                let a = (s + rnd() * (n - s), w + rnd() * (e - w));
                let b = (s + rnd() * (n - s), w + rnd() * (e - w));
                let t = std::time::Instant::now();
                let r = g.route(a, b, p);
                times.push(t.elapsed().as_secs_f64() * 1000.0);
                match r {
                    Ok(r) => {
                        ok += 1;
                        km += r.distance_m / 1000.0;
                    }
                    Err(RouteError::NoRoute) => none += 1,
                    Err(_) => far += 1,
                }
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{:?}: {ok} routes (mean {:.1} km), {far} off-road, {none} no route; query incl. snapping and steps: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
                p,
                km / ok.max(1) as f64,
                times[times.len() / 2],
                times[times.len() * 95 / 100],
                times[times.len() - 1]
            );
        }
    }

    #[test]
    fn bad_files_are_refused() {
        assert!(RoadGraph::from_bytes(b"nope").is_err());
        let mut b = MAGIC.to_vec();
        b.extend_from_slice(&[1, 2, 3]);
        assert!(RoadGraph::from_bytes(&b).is_err());
    }
}
