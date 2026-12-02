//! Place-name search over `maps/gazetteer-<region>.sqlite`.
//!
//! The file is built by `tools/map-build` from the same OSM extract as the basemap.
//! It holds one `places` row per named place (settlements, peaks, water bodies, and
//! the POI kinds the basemap keeps) and a contentless FTS5 index over the name plus
//! a few words for the kind ("hospital", "gas station", ...), so "hospital" finds
//! every hospital and "mission" finds Mission Hospital.
//!
//! Like the library index, the file is opened read-only and immutable: no locks and
//! no `-wal` files on the stick.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{Connection, OpenFlags, params};
use serde::Serialize;

pub const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE places (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    lat REAL NOT NULL,
    lon REAL NOT NULL,
    importance INTEGER NOT NULL DEFAULT 0,
    area TEXT
);
CREATE VIRTUAL TABLE places_fts USING fts5(
    name, kind_words, content='', tokenize='unicode61 remove_diacritics 2'
);
";

/// Candidates read from FTS before ranking in Rust.
const CANDIDATES: usize = 400;
/// At most this many words from one query.
const MAX_TERMS: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    pub name: String,
    /// `city`, `town`, `village`, `hamlet`, `suburb`, `locality`, `peak`, `water`,
    /// `hospital`, `pharmacy`, `fuel`, `police`, `fire_station`, `shelter`,
    /// `drinking_water` (tagged for drinking in OSM), `water_source` (a well, tank, or
    /// water point that may not be drinkable), `spring`, `assembly_point`, ...
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    /// Region id of the gazetteer it came from.
    pub region: String,
    /// Where it is, for places from the world gazetteer: "North Carolina, United
    /// States". Older files and regional gazetteers have none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    /// From the world overview map (towns and main roads only), not a detailed region.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub overview: bool,
    #[serde(skip)]
    pub importance: i64,
}

/// Words indexed with a kind, so plain-language searches find it.
pub fn kind_words(kind: &str) -> &'static str {
    match kind {
        "hospital" => "hospital medical emergency room er",
        "clinic" => "clinic medical doctor",
        "pharmacy" => "pharmacy drugstore chemist",
        "fuel" => "fuel gas station petrol",
        "police" => "police station sheriff",
        "fire_station" => "fire station department",
        "shelter" => "shelter emergency",
        "drinking_water" => "drinking water source tap fountain",
        "water_source" => "water source well tank",
        "spring" => "spring water source",
        "assembly_point" => "assembly point meeting point evacuation",
        "water" => "lake pond reservoir water",
        "peak" => "mountain peak summit",
        "city" => "city",
        "town" => "town",
        "village" => "village town",
        "hamlet" => "hamlet community",
        "suburb" | "neighbourhood" => "neighborhood",
        // Kinds the region add-on gazetteers (GeoNames) add.
        "school" => "school college",
        "airport" => "airport airfield",
        "hut" => "hut cabin",
        "camp" => "camp campground",
        "stream" => "stream creek river",
        "waterfall" => "waterfall falls",
        "glacier" => "glacier",
        "pass" => "pass gap",
        "island" => "island",
        "beach" => "beach",
        "park" => "park reserve",
        _ => "",
    }
}

/// Settlements: used to resolve "near Asheville".
pub fn is_settlement(kind: &str) -> bool {
    matches!(
        kind,
        "city" | "town" | "village" | "hamlet" | "suburb" | "neighbourhood" | "locality"
    )
}

/// Default importance for a kind (bigger sorts first among equal matches).
pub fn importance(kind: &str) -> i64 {
    match kind {
        "city" => 100,
        "town" => 80,
        "village" => 60,
        "hospital" => 55,
        "suburb" => 45,
        "hamlet" => 40,
        "peak" | "water" => 30,
        "neighbourhood" | "locality" => 20,
        _ => 10,
    }
}

/// Lowercased letter and digit runs, like the `unicode61` tokenizer.
pub fn tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in text.split(|c: char| !c.is_alphanumeric()) {
        let w = w.to_lowercase();
        if w.is_empty() || w.chars().count() > 40 || out.contains(&w) {
            continue;
        }
        out.push(w);
        if out.len() == MAX_TERMS {
            break;
        }
    }
    out
}

/// A safe FTS5 MATCH expression: only quoted alphanumeric prefix terms and `OR`.
/// `all` joins terms with AND (implicit), otherwise with OR.
pub fn match_expression(input: &str, all: bool) -> Option<String> {
    let t = tokens(input);
    if t.is_empty() {
        return None;
    }
    let parts: Vec<String> = t.iter().map(|w| format!("\"{w}\"*")).collect();
    Some(parts.join(if all { " " } else { " OR " }))
}

pub struct Gazetteer {
    pub region: String,
    /// The gazetteer of the world overview map ([`crate::RegionPack::overview`]).
    pub overview: bool,
    /// The file has the `area` column (files from before the world map do not).
    has_area: bool,
    /// Every kind in the file, when it has the [`PLACES_INDEX`] index (files from
    /// before the North America pack do not, and are scanned in full).
    kinds: Option<Vec<String>>,
    conn: Mutex<Connection>,
}

/// The index [`Gazetteer::nearest`] searches a box with. Added to the file by
/// [`GazetteerWriter::finish`]; a continent's place list is millions of rows, too
/// many to scan for each "Ask about this spot".
pub const PLACES_INDEX: &str = "places_kind_lat";

/// Half-heights (degrees of latitude) of the boxes [`Gazetteer::nearest`] tries,
/// smallest first. The last holds the whole world.
const NEAREST_WINDOWS: [f64; 6] = [0.05, 0.2, 0.8, 3.2, 12.8, 400.0];

impl Gazetteer {
    pub fn open(path: &Path, region: &str) -> anyhow::Result<Self> {
        let abs = std::path::absolute(path)?;
        let uri = format!(
            "file:{}?immutable=1",
            abs.to_string_lossy()
                .replace('\\', "/")
                .replace('%', "%25")
                .replace('?', "%3f")
                .replace('#', "%23")
        );
        let conn = Connection::open_with_flags(
            uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )?;
        conn.query_row("SELECT count(*) FROM places", [], |r| r.get::<_, i64>(0))?;
        let has_area = conn
            .prepare("SELECT 1 FROM pragma_table_info('places') WHERE name = 'area'")?
            .exists([])?;
        let indexed = conn
            .prepare("SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = ?1")?
            .exists([PLACES_INDEX])?;
        let kinds = if indexed {
            // One index seek per kind, not a pass over every place.
            let mut stmt = conn.prepare(
                "WITH RECURSIVE k(kind) AS (
                     SELECT min(kind) FROM places
                     UNION ALL
                     SELECT (SELECT min(kind) FROM places WHERE kind > k.kind) FROM k
                     WHERE k.kind IS NOT NULL
                 )
                 SELECT kind FROM k WHERE kind IS NOT NULL",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            Some(rows.collect::<Result<Vec<_>, _>>()?)
        } else {
            None
        };
        Ok(Self {
            region: region.to_string(),
            overview: false,
            has_area,
            kinds,
            conn: Mutex::new(conn),
        })
    }

    fn area_column(&self) -> &'static str {
        if self.has_area { "p.area" } else { "NULL" }
    }

    fn place(&self, r: &rusqlite::Row<'_>) -> rusqlite::Result<Place> {
        Ok(Place {
            name: r.get(0)?,
            kind: r.get(1)?,
            lat: r.get(2)?,
            lon: r.get(3)?,
            importance: r.get(4)?,
            area: r.get(5)?,
            region: self.region.clone(),
            overview: self.overview,
        })
    }

    pub fn place_count(&self) -> anyhow::Result<u64> {
        let c = self.lock()?;
        Ok(c.query_row("SELECT count(*) FROM places", [], |r| r.get::<_, i64>(0))? as u64)
    }

    fn lock(&self) -> anyhow::Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| anyhow::anyhow!("gazetteer lock poisoned"))
    }

    /// FTS candidates for `query`, best text match first. All words must match;
    /// if nothing does, any word may.
    pub fn candidates(&self, query: &str) -> anyhow::Result<Vec<(Place, f64)>> {
        let out = self.matches(query, true)?;
        if !out.is_empty() || tokens(query).len() < 2 {
            return Ok(out);
        }
        self.matches(query, false)
    }

    /// FTS matches for `query` with every word (`all`) or any word, best first.
    pub fn matches(&self, query: &str, all: bool) -> anyhow::Result<Vec<(Place, f64)>> {
        let Some(expr) = match_expression(query, all) else {
            return Ok(Vec::new());
        };
        let c = self.lock()?;
        let mut stmt = c.prepare_cached(&format!(
            "SELECT p.name, p.kind, p.lat, p.lon, p.importance, {}, bm25(places_fts, 10.0, 1.0)
             FROM places_fts JOIN places p ON p.id = places_fts.rowid
             WHERE places_fts MATCH ?1 ORDER BY bm25(places_fts, 10.0, 1.0) LIMIT ?2",
            self.area_column()
        ))?;
        let rows = stmt.query_map(params![expr, CANDIDATES as i64], |r| {
            Ok((self.place(r)?, r.get::<_, f64>(6)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// FTS matches for `query` with every word (`all`) or any word, nearest to a
    /// point first (the flat-earth estimate of [`Gazetteer::nearest`]), with their
    /// text scores. Near a point the list is read nearest first, and with thousands
    /// of matches ("hospital" in a continent) the best text matches can all be far
    /// from it.
    pub fn matches_near(
        &self,
        query: &str,
        all: bool,
        lat: f64,
        lon: f64,
    ) -> anyhow::Result<Vec<(Place, f64)>> {
        let Some(expr) = match_expression(query, all) else {
            return Ok(Vec::new());
        };
        let k = lat.to_radians().cos().powi(2);
        let c = self.lock()?;
        let mut stmt = c.prepare_cached(&format!(
            "SELECT p.name, p.kind, p.lat, p.lon, p.importance, {}, bm25(places_fts, 10.0, 1.0)
             FROM places_fts JOIN places p ON p.id = places_fts.rowid
             WHERE places_fts MATCH ?1
             ORDER BY (p.lat - ?3) * (p.lat - ?3) + (p.lon - ?4) * (p.lon - ?4) * ?5 LIMIT ?2",
            self.area_column()
        ))?;
        let rows = stmt.query_map(params![expr, CANDIDATES as i64, lat, lon, k], |r| {
            Ok((self.place(r)?, r.get::<_, f64>(6)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

impl Gazetteer {
    /// Places nearest to a point, of the given kinds (any kind when empty), closest
    /// first by a flat-earth estimate. With the [`PLACES_INDEX`] index, boxes of
    /// growing size around the point are searched until the nearest `limit` are
    /// sure to be in the box; files without it are scanned in full.
    pub fn nearest(
        &self,
        lat: f64,
        lon: f64,
        kinds: &[&str],
        limit: usize,
    ) -> anyhow::Result<Vec<Place>> {
        self.nearest_within(lat, lon, kinds, limit, f64::INFINITY)
    }

    /// [`Gazetteer::nearest`], looking no farther than `within` degrees of
    /// latitude (and as far east and west), so a point far out at sea does not
    /// search the whole file. Places near the corners of that box can be a little
    /// farther than `within`; callers that need a distance filter by it.
    pub fn nearest_within(
        &self,
        lat: f64,
        lon: f64,
        kinds: &[&str],
        limit: usize,
        within: f64,
    ) -> anyhow::Result<Vec<Place>> {
        let k = lat.to_radians().cos().powi(2);
        // `d` degrees of latitude, and as far in longitude.
        let around = |d: f64| {
            let w = if k > 1e-12 { d / k.sqrt() } else { 360.0 };
            [lon - w, lat - d, lon + w, lat + d]
        };
        let Some(every_kind) = &self.kinds else {
            let bbox = within.is_finite().then(|| around(within));
            return self.nearest_in_box(lat, lon, k, kinds, limit, bbox);
        };
        if limit == 0 {
            return Ok(Vec::new());
        }
        // Any kind: each kind in turn, so the index is used.
        let kinds: Vec<&str> = if kinds.is_empty() {
            every_kind.iter().map(String::as_str).collect()
        } else {
            kinds.to_vec()
        };
        let metric = |p: &Place| (p.lat - lat).powi(2) + (p.lon - lon).powi(2) * k;
        let windows = NEAREST_WINDOWS
            .into_iter()
            .filter(|&d| d < within)
            .chain(within.is_finite().then_some(within));
        let mut out = Vec::new();
        for d in windows {
            out = self.nearest_in_box(lat, lon, k, &kinds, limit, Some(around(d)))?;
            // Every place outside the box is farther than `d`, so when the last of
            // the nearest `limit` in the box is within `d`, they are the nearest.
            if out.len() == limit && out.last().is_some_and(|p| metric(p) <= d * d) {
                break;
            }
        }
        Ok(out)
    }

    /// The `limit` places nearest a point, of the given kinds (any when empty),
    /// inside `bbox` (`[west, south, east, north]`) when given.
    fn nearest_in_box(
        &self,
        lat: f64,
        lon: f64,
        k: f64,
        kinds: &[&str],
        limit: usize,
        bbox: Option<[f64; 4]>,
    ) -> anyhow::Result<Vec<Place>> {
        use rusqlite::types::Value;
        let mut values: Vec<Value> = vec![lat.into(), lon.into(), k.into(), (limit as i64).into()];
        let mut filter = Vec::new();
        if !kinds.is_empty() {
            let first = values.len() + 1;
            filter.push(format!(
                "p.kind IN ({})",
                (first..first + kinds.len())
                    .map(|i| format!("?{i}"))
                    .collect::<Vec<_>>()
                    .join(",")
            ));
            values.extend(kinds.iter().map(|s| Value::from(s.to_string())));
        }
        if let Some([west, south, east, north]) = bbox {
            let i = values.len() + 1;
            filter.push(format!(
                "p.lat BETWEEN ?{} AND ?{} AND p.lon BETWEEN ?{} AND ?{}",
                i,
                i + 1,
                i + 2,
                i + 3
            ));
            values.extend([south.into(), north.into(), west.into(), east.into()]);
        }
        let filter = if filter.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", filter.join(" AND "))
        };
        let sql = format!(
            "SELECT p.name, p.kind, p.lat, p.lon, p.importance, {} FROM places p {filter}
             ORDER BY (p.lat - ?1) * (p.lat - ?1) + (p.lon - ?2) * (p.lon - ?2) * ?3 LIMIT ?4",
            self.area_column()
        );
        let c = self.lock()?;
        let mut stmt = c.prepare_cached(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values), |r| self.place(r))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

/// How well a name matches a query: 0 for the same words, 1 when the name starts
/// with them, 2 otherwise.
pub fn name_tier(query: &str, name: &str) -> u8 {
    let q = tokens(query).join(" ");
    let n = tokens(name).join(" ");
    if n == q {
        0
    } else if n.starts_with(&q) {
        1
    } else {
        2
    }
}

/// Order candidates: exact name, then name prefix, then importance, then BM25.
pub fn rank(query: &str, mut hits: Vec<(Place, f64)>, limit: usize) -> Vec<Place> {
    let tier = |p: &Place| name_tier(query, &p.name);
    hits.sort_by(|(a, sa), (b, sb)| {
        tier(a)
            .cmp(&tier(b))
            .then(b.importance.cmp(&a.importance))
            .then(sa.total_cmp(sb))
            .then(a.name.cmp(&b.name))
    });
    let mut seen = std::collections::HashSet::new();
    hits.into_iter()
        .map(|(p, _)| p)
        // The same place mapped as a node and an area shows up twice.
        .filter(|p| {
            seen.insert((
                p.name.to_lowercase(),
                p.kind.clone(),
                (p.lat * 200.0).round() as i64,
                (p.lon * 200.0).round() as i64,
            ))
        })
        .take(limit)
        .collect()
}

/// Great-circle distance in kilometres.
pub fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = (lat2 - lat1).to_radians();
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    6371.0 * 2.0 * a.sqrt().asin()
}

/// Initial bearing in degrees (0 = north, clockwise) from the first point to the second.
pub fn bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dl = (lon2 - lon1).to_radians();
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

/// "north", "northeast", ... for a bearing in degrees.
pub fn compass(deg: f64) -> &'static str {
    const NAMES: [&str; 8] = [
        "north",
        "northeast",
        "east",
        "southeast",
        "south",
        "southwest",
        "west",
        "northwest",
    ];
    NAMES[((deg.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}

/// Writes a gazetteer file (used by `tools/map-build` and tests).
pub struct GazetteerWriter {
    conn: Connection,
}

impl GazetteerWriter {
    pub fn create(path: &Path) -> anyhow::Result<Self> {
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; BEGIN;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn add(&self, name: &str, kind: &str, lat: f64, lon: f64) -> anyhow::Result<()> {
        self.add_place(name, kind, lat, lon, importance(kind), None)
    }

    /// A place with its own importance and an optional area ("North Carolina,
    /// United States"). The area words are searchable with the kind words, so
    /// "paris france" finds Paris, France.
    pub fn add_place(
        &self,
        name: &str,
        kind: &str,
        lat: f64,
        lon: f64,
        importance: i64,
        area: Option<&str>,
    ) -> anyhow::Result<()> {
        let name = name.trim();
        if name.is_empty() || !lat.is_finite() || !lon.is_finite() {
            return Ok(());
        }
        let area = area.map(str::trim).filter(|a| !a.is_empty());
        self.conn
            .prepare_cached(
                "INSERT INTO places (name, kind, lat, lon, importance, area) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![name, kind, lat, lon, importance, area])?;
        let id = self.conn.last_insert_rowid();
        let words = match area {
            Some(a) => format!("{} {a}", kind_words(kind)),
            None => kind_words(kind).to_string(),
        };
        self.conn
            .prepare_cached("INSERT INTO places_fts (rowid, name, kind_words) VALUES (?1, ?2, ?3)")?
            .execute(params![id, name, words])?;
        Ok(())
    }

    pub fn set_meta(&self, key: &str, value: &str) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn finish(self) -> anyhow::Result<()> {
        self.conn.execute_batch(&format!(
            "COMMIT;
             CREATE INDEX {PLACES_INDEX} ON places(kind, lat, lon);
             INSERT INTO places_fts(places_fts) VALUES ('optimize');
             VACUUM;"
        ))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_expression_is_safe() {
        for nasty in [
            "name:x",
            "NEAR(a b)",
            "a AND NOT b",
            "\"unbalanced",
            "x) OR (y",
            "*",
            "-a ^b",
        ] {
            if let Some(e) = match_expression(nasty, true) {
                assert!(
                    e.chars()
                        .all(|c| c.is_alphanumeric() || matches!(c, '"' | '*' | ' ')),
                    "{e}"
                );
            }
        }
        assert_eq!(match_expression("?!", true), None);
        assert_eq!(
            match_expression("Black Mountain", false).unwrap(),
            "\"black\"* OR \"mountain\"*"
        );
    }

    #[test]
    fn opens_files_without_the_area_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gazetteer-old.sqlite");
        let c = Connection::open(&path).unwrap();
        c.execute_batch(&SCHEMA.replace(",\n    area TEXT", ""))
            .unwrap();
        c.execute(
            "INSERT INTO places (id, name, kind, lat, lon, importance) VALUES (1, 'Weaverville', 'town', 35.7, -82.56, 80)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO places_fts (rowid, name, kind_words) VALUES (1, 'Weaverville', 'town')",
            [],
        )
        .unwrap();
        drop(c);
        let g = Gazetteer::open(&path, "old").unwrap();
        assert!(!g.has_area);
        let hits = g.candidates("weaverville").unwrap();
        assert_eq!(hits[0].0.name, "Weaverville");
        assert_eq!(hits[0].0.area, None);
        assert_eq!(
            g.nearest(35.7, -82.56, &[], 1).unwrap()[0].name,
            "Weaverville"
        );
    }

    #[test]
    fn nearest_with_the_index_matches_a_full_scan() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gazetteer-many.sqlite");
        let w = GazetteerWriter::create(&path).unwrap();
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut unit = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        for i in 0..20_000 {
            let kind = match i % 100 {
                0 => "hospital",
                1..=40 => "stream",
                41..=70 => "town",
                _ => "peak",
            };
            let (lat, lon) = (5.0 + 79.0 * unit(), -170.0 + 159.0 * unit());
            w.add(&format!("P{i}"), kind, lat, lon).unwrap();
        }
        w.finish().unwrap();
        let g = Gazetteer::open(&path, "many").unwrap();
        assert_eq!(
            g.kinds.as_deref().unwrap(),
            ["hospital", "peak", "stream", "town"]
        );
        let kind_sets: [&[&str]; 5] = [
            &[],
            &["hospital"],
            &["town", "peak"],
            &["no-such-kind"],
            &["hospital", "no-such-kind"],
        ];
        for i in 0..300 {
            // Inside the places, at their edges, and far outside (the far south,
            // near the pole, past 180 degrees).
            let (lat, lon) = match i % 4 {
                0 | 1 => (5.0 + 79.0 * unit(), -170.0 + 159.0 * unit()),
                2 => (-60.0 + 149.9 * unit(), -180.0 + 360.0 * unit()),
                _ => (89.99, 179.9),
            };
            let kinds = kind_sets[i % kind_sets.len()];
            let limit = 1 + i % 8;
            let k = lat.to_radians().cos().powi(2);
            let fast: Vec<String> = g
                .nearest(lat, lon, kinds, limit)
                .unwrap()
                .into_iter()
                .map(|p| p.name)
                .collect();
            let scan = g.nearest_in_box(lat, lon, k, kinds, limit, None).unwrap();
            let names = |v: &[Place]| v.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
            assert_eq!(fast, names(&scan), "{lat},{lon} {kinds:?} {limit}");

            // With a radius: the nearest that are within it, then perhaps a few
            // more from the corners of the box, never anything outside the box.
            let within = [0.1, 1.0, 5.0][i % 3];
            let capped = g.nearest_within(lat, lon, kinds, limit, within).unwrap();
            let metric = |p: &Place| (p.lat - lat).powi(2) + (p.lon - lon).powi(2) * k;
            let close: Vec<Place> = scan
                .into_iter()
                .filter(|p| metric(p) <= within * within)
                .collect();
            assert_eq!(
                names(&capped[..close.len()]),
                names(&close),
                "{lat},{lon} {kinds:?} {limit} within {within}"
            );
            assert!(capped.iter().all(|p| (p.lat - lat).abs() <= within));
        }
    }

    #[test]
    fn files_without_the_index_are_scanned() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gazetteer-old.sqlite");
        let w = GazetteerWriter::create(&path).unwrap();
        w.add("Weaverville", "town", 35.7, -82.56).unwrap();
        w.add("Mission Hospital", "hospital", 35.58, -82.55)
            .unwrap();
        w.finish().unwrap();
        let c = Connection::open(&path).unwrap();
        c.execute_batch(&format!("DROP INDEX {PLACES_INDEX}"))
            .unwrap();
        drop(c);
        let g = Gazetteer::open(&path, "old").unwrap();
        assert!(g.kinds.is_none());
        let near = g.nearest(35.6, -82.55, &[], 5).unwrap();
        assert_eq!(near[0].name, "Mission Hospital");
        assert_eq!(near.len(), 2);
        assert_eq!(
            g.nearest(35.6, -82.55, &["town"], 5).unwrap()[0].name,
            "Weaverville"
        );
        let close = g.nearest_within(35.6, -82.55, &[], 5, 0.05).unwrap();
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].name, "Mission Hospital");
    }

    #[test]
    fn compass_names() {
        assert_eq!(compass(0.0), "north");
        assert_eq!(compass(91.0), "east");
        assert_eq!(compass(350.0), "north");
        assert_eq!(compass(-90.0), "west");
        // Weaverville is north of Asheville.
        assert_eq!(
            compass(bearing_deg(35.5951, -82.5515, 35.6970, -82.5607)),
            "north"
        );
    }

    #[test]
    fn distance_is_sane() {
        // Asheville to Black Mountain, about 21 km.
        let d = distance_km(35.5951, -82.5515, 35.6179, -82.3212);
        assert!((d - 21.0).abs() < 1.5, "{d}");
    }
}
