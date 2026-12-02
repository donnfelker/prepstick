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
    conn: Mutex<Connection>,
}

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
        Ok(Self {
            region: region.to_string(),
            overview: false,
            has_area,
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
}

impl Gazetteer {
    /// Places nearest to a point, of the given kinds (any kind when empty), closest
    /// first by a flat-earth estimate. A full scan; gazetteers are small.
    pub fn nearest(
        &self,
        lat: f64,
        lon: f64,
        kinds: &[&str],
        limit: usize,
    ) -> anyhow::Result<Vec<Place>> {
        let k = lat.to_radians().cos().powi(2);
        let filter = if kinds.is_empty() {
            String::new()
        } else {
            format!(
                "WHERE kind IN ({})",
                (0..kinds.len())
                    .map(|i| format!("?{}", i + 5))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        let sql = format!(
            "SELECT p.name, p.kind, p.lat, p.lon, p.importance, {} FROM places p {filter}
             ORDER BY (lat - ?1) * (lat - ?1) + (lon - ?2) * (lon - ?2) * ?3 LIMIT ?4",
            self.area_column()
        );
        let c = self.lock()?;
        let mut stmt = c.prepare_cached(&sql)?;
        let mut values: Vec<rusqlite::types::Value> =
            vec![lat.into(), lon.into(), k.into(), (limit as i64).into()];
        values.extend(
            kinds
                .iter()
                .map(|s| rusqlite::types::Value::from(s.to_string())),
        );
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
        self.conn.execute_batch(
            "COMMIT; INSERT INTO places_fts(places_fts) VALUES ('optimize'); VACUUM;",
        )?;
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
