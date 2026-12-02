//! Continent-sized regions (the North America pack, `docs/maps.md`): a region whose
//! boxes span a continent, beside a state add-on and a topo region inside it, and a
//! gazetteer with many places of one kind.
//!
//! `continent_gazetteer_timings` is a benchmark, ignored by default:
//!
//! ```text
//! cargo test -p prepstick-maps --release -- --ignored --nocapture continent_gazetteer_timings
//! ```
//!
//! `PREPSTICK_BENCH_PLACES` sets the number of synthetic places (default 2,000,000).

use std::time::Instant;

use super::*;

/// The North America boxes from `tools/map-build/regions.json`, so these tests
/// follow the real catalog.
fn na_boxes() -> Vec<[f64; 4]> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/map-build/regions.json"
    );
    let catalog: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let na = catalog["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "north-america")
        .unwrap();
    serde_json::from_value(na["boxes"].clone()).unwrap()
}

/// A small deterministic generator, so a run makes the same places every time.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
}

/// A Protomaps region pack as `map-build extract-region` writes it.
struct Pack<'a> {
    id: &'a str,
    name: &'a str,
    max_zoom: u8,
    bounds: [f64; 4],
    boxes: Vec<[f64; 4]>,
    safety_pois: bool,
}

/// The North America pack: z13, places from GeoNames only.
fn na() -> Pack<'static> {
    let boxes = na_boxes();
    let edge = |i: usize, f: fn(f64, f64) -> f64| boxes.iter().map(|b| b[i]).reduce(f).unwrap();
    Pack {
        id: "north-america",
        name: "North America",
        max_zoom: 13,
        bounds: [
            edge(0, f64::min),
            edge(1, f64::min),
            edge(2, f64::max),
            edge(3, f64::max),
        ],
        boxes,
        safety_pois: false,
    }
}

/// North America's box around Honolulu: the Hawaii add-on has the same one.
fn hawaii_box() -> [f64; 4] {
    *na_boxes()
        .iter()
        .find(|b| b[0] <= -157.86 && -157.86 <= b[2] && b[1] <= 21.31 && 21.31 <= b[3])
        .unwrap()
}

impl Pack<'_> {
    /// Write a basemap header with `bounds`, a gazetteer of `places`, and
    /// `region-<id>.json` with `boxes`.
    fn write(&self, d: &Path, places: &[(&str, &str, f64, f64)]) {
        let id = self.id;
        let g = GazetteerWriter::create(&d.join(format!("gazetteer-{id}.sqlite"))).unwrap();
        for (n, kind, lat, lon) in places {
            g.add(n, kind, *lat, *lon).unwrap();
        }
        g.finish().unwrap();
        std::fs::write(
            d.join(format!("basemap-{id}.pmtiles")),
            pmtiles::fake_header(1, 0, self.max_zoom, self.bounds),
        )
        .unwrap();
        std::fs::write(
            d.join(format!("region-{id}.json")),
            format!(
                r#"{{"name":"{}","schema":"protomaps","boxes":{},"safety_pois":{}}}"#,
                self.name,
                serde_json::to_string(&self.boxes).unwrap(),
                self.safety_pois
            ),
        )
        .unwrap();
    }
}

/// The Asheville fixture (a topo region), North Carolina and Hawaii add-ons, and
/// a North America pack whose place list has no OSM safety places.
fn continent_fixture() -> (tempfile::TempDir, Maps) {
    let (dir, _) = tests::fixture();
    let d = dir.path();
    Pack {
        id: "us-nc",
        name: "North Carolina",
        max_zoom: 15,
        bounds: [-84.33, 33.75, -75.4, 36.6],
        boxes: vec![[-84.33, 33.75, -75.4, 36.6]],
        safety_pois: true,
    }
    .write(
        d,
        &[
            ("Raleigh", "city", 35.7796, -78.6382),
            ("WakeMed Raleigh Campus", "hospital", 35.7846, -78.5878),
        ],
    );
    Pack {
        id: "us-hi",
        name: "Hawaii",
        max_zoom: 15,
        bounds: hawaii_box(),
        boxes: vec![hawaii_box()],
        safety_pois: true,
    }
    .write(
        d,
        &[
            ("Honolulu", "city", 21.3069, -157.8583),
            ("The Queen's Medical Center", "hospital", 21.3076, -157.8524),
        ],
    );
    na().write(
        d,
        &[
            ("Honolulu", "city", 21.3069, -157.8583),
            ("Raleigh", "city", 35.7796, -78.6382),
            ("Toronto", "city", 43.6532, -79.3832),
            ("Toronto General Hospital", "hospital", 43.6590, -79.3880),
            ("Nuuk", "town", 64.1814, -51.6941),
            ("Mexico City", "city", 19.4326, -99.1332),
        ],
    );
    let maps = Maps::open(d).unwrap();
    (dir, maps)
}

#[test]
fn continent_region_is_detailed_inside_its_boxes_only() {
    let (_d, maps) = continent_fixture();
    let na = maps
        .regions()
        .iter()
        .find(|r| r.id == "north-america")
        .unwrap();
    assert_eq!(na.boxes, na_boxes());
    assert_eq!(na.layers[0].max_zoom, 13);
    // Toronto, Mexico City, Nuuk (the Greenland boxes), Honolulu, Adak in the
    // Aleutians, and Asheville are detailed.
    for (lat, lon) in [
        (43.65, -79.38),
        (19.43, -99.13),
        (64.18, -51.69),
        (21.31, -157.86),
        (51.88, -176.66),
        (35.6, -82.55),
    ] {
        assert!(maps.in_detail(lat, lon, 0.0), "{lat},{lon}");
        let s = maps.spot(lat, lon).unwrap();
        assert!(!s.outside_region, "{lat},{lon}");
    }
    // Inside the union of the boxes but in none of them: the North Atlantic between
    // Newfoundland and Ireland, Iceland, and Caracas.
    for (lat, lon) in [(50.0, -30.0), (64.1, -21.9), (10.48, -66.9)] {
        assert!(!na.covers(lat, lon, 0.0), "{lat},{lon}");
        assert!(maps.spot(lat, lon).unwrap().outside_region, "{lat},{lon}");
    }
    // Far away.
    assert!(maps.spot(48.85, 2.35).unwrap().outside_region);
}

#[test]
fn spot_names_the_most_specific_region() {
    let (_d, maps) = continent_fixture();
    // Asheville: the topo region, inside the state add-on, inside North America.
    let s = maps.spot(35.6, -82.551).unwrap();
    assert_eq!(s.region.as_deref(), Some("Test County"));
    // Raleigh: the state add-on, not the continent.
    let s = maps.spot(35.78, -78.64).unwrap();
    assert_eq!(s.region.as_deref(), Some("North Carolina"));
    assert!(s.notice.is_none(), "{:?}", s.notice);
    assert_eq!(s.nearest["hospital"].name, "WakeMed Raleigh Campus");
    // The same town from two gazetteers is listed once.
    assert_eq!(
        s.nearby.iter().filter(|p| p.name == "Raleigh").count(),
        1,
        "{:?}",
        s.nearby
    );
    // Toronto: only the continent, whose place list has few safety places.
    let s = maps.spot(43.65, -79.38).unwrap();
    assert_eq!(s.region.as_deref(), Some("North America"));
    assert!(
        s.notice.as_deref().unwrap().contains("North America"),
        "{:?}",
        s.notice
    );
    // Honolulu: the Hawaii add-on's box is the same as North America's there, so
    // the smaller region is named, and its safety places count.
    let s = maps.spot(21.31, -157.86).unwrap();
    assert_eq!(s.region.as_deref(), Some("Hawaii"));
    assert!(s.notice.is_none(), "{:?}", s.notice);
    assert_eq!(s.nearest["hospital"].name, "The Queen's Medical Center");
}

/// Far out at sea but inside a North America box: nothing is nearby, and the
/// nearest places of each kind are still found, far away.
#[test]
fn spot_at_sea_inside_the_continent() {
    let (_d, maps) = continent_fixture();
    let s = maps.spot(30.0, -140.0).unwrap();
    assert!(!s.outside_region);
    assert_eq!(s.region.as_deref(), Some("North America"));
    assert!(s.nearby.is_empty(), "{:?}", s.nearby);
    assert!(s.nearest["settlement"].distance_km > 1000.0);
}

#[test]
fn routes_in_the_continent_without_a_road_graph_say_no_roads() {
    let (_d, maps) = continent_fixture();
    // Toronto to Montreal: detailed (not "world map only") but no road graph.
    let e = maps
        .route((43.65, -79.38), (45.5, -73.57), Profile::Car)
        .unwrap_err();
    assert_eq!(e, RouteFailure::NoRoads);
}

/// One hospital near the origin whose name does not say "hospital", and many far
/// away whose names do: text rank alone would keep only the far ones.
#[test]
fn nearest_of_many_matches_is_found() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let mut rng = Rng(7);
    let far: Vec<(String, f64, f64)> = (0..1500)
        .map(|i| {
            (
                format!("Town{i} Hospital"),
                rng.range(40.0, 49.0),
                rng.range(-123.0, -70.0),
            )
        })
        .collect();
    let mut places: Vec<(&str, &str, f64, f64)> = far
        .iter()
        .map(|(n, lat, lon)| (n.as_str(), "hospital", *lat, *lon))
        .collect();
    places.push(("Mission Health", "hospital", 35.5776, -82.5490));
    places.push(("Asheville", "city", 35.5951, -82.5515));
    na().write(d, &places);
    let maps = Maps::open(d).unwrap();
    let near = maps.search_near("hospital", 35.6, -82.55, 5).unwrap();
    assert_eq!(near[0].0.name, "Mission Health", "{:?}", &near[..2]);
    assert!(near[0].1 < 5.0);
    let out = tools::execute(&maps, r#"{"query":"hospital","near":"Asheville"}"#, None);
    assert_eq!(out.show.unwrap().name, "Mission Health", "{}", out.content);
    // Nearest of a kind, as "Ask about this spot" asks for it.
    let s = maps.spot(35.6, -82.55).unwrap();
    assert_eq!(s.nearest["hospital"].name, "Mission Health");
}

/// Kinds in a GeoNames region gazetteer, with rough shares of the places.
const KINDS: &[(&str, f64)] = &[
    ("stream", 0.22),
    ("water", 0.12),
    ("school", 0.10),
    ("hamlet", 0.08),
    ("peak", 0.07),
    ("park", 0.06),
    ("village", 0.06),
    ("island", 0.04),
    ("locality", 0.04),
    ("suburb", 0.03),
    ("spring", 0.03),
    ("camp", 0.02),
    ("town", 0.02),
    ("pass", 0.015),
    ("airport", 0.01),
    ("fire_station", 0.008),
    ("hospital", 0.005),
    ("clinic", 0.005),
    ("police", 0.005),
    ("waterfall", 0.005),
    ("beach", 0.005),
    ("hut", 0.005),
    ("glacier", 0.002),
    ("city", 0.003),
];

const SYLLABLES: &[&str] = &[
    "ash", "bel", "cor", "dan", "el", "fair", "glen", "har", "iver", "jack", "ken", "lin", "mar",
    "new", "oak", "pine", "quin", "rock", "san", "tal", "ver", "wil", "york", "zion",
];

fn synthetic_name(rng: &mut Rng, kind: &str) -> String {
    let n = 2 + (rng.next() % 2) as usize;
    let mut s: String = (0..n)
        .map(|_| SYLLABLES[(rng.next() % SYLLABLES.len() as u64) as usize])
        .collect();
    if let Some(c) = s.get(..1) {
        s = c.to_uppercase() + &s[1..];
    }
    match kind {
        "stream" => format!("{s} Creek"),
        "water" => format!("{s} Lake"),
        "school" => format!("{s} Elementary School"),
        "peak" => format!("{s} Mountain"),
        "hospital" if rng.unit() < 0.6 => format!("{s} Hospital"),
        "hospital" => format!("{s} Medical Center"),
        _ => s,
    }
}

/// Where synthetic places go: most in the lower 48, then Canada, Mexico and
/// Central America, and the rest anywhere in the first box.
fn synthetic_point(rng: &mut Rng) -> (f64, f64) {
    let u = rng.unit();
    let b = if u < 0.70 {
        [-124.7, 25.0, -67.0, 49.0]
    } else if u < 0.85 {
        [-140.0, 42.0, -52.0, 70.0]
    } else if u < 0.95 {
        [-117.0, 7.0, -77.0, 32.5]
    } else {
        [-170.0, 5.0, -50.0, 84.0]
    };
    (rng.range(b[1], b[3]), rng.range(b[0], b[2]))
}

fn timed<T>(label: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    println!("{label:<52} {:>9.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    out
}

#[test]
#[ignore = "benchmark: builds a multi-million place gazetteer"]
fn continent_gazetteer_timings() {
    let n: usize = std::env::var("PREPSTICK_BENCH_PLACES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2_000_000);
    let keep = std::env::var("PREPSTICK_BENCH_DIR").ok();
    let tmp = tempfile::tempdir().unwrap();
    let d = keep.as_deref().map(Path::new).unwrap_or(tmp.path());
    std::fs::create_dir_all(d).unwrap();
    let gz = d.join("gazetteer-north-america.sqlite");
    if !gz.exists() {
        timed(&format!("build gazetteer, {n} places"), || {
            let g = GazetteerWriter::create(&gz).unwrap();
            let mut rng = Rng(42);
            let total: f64 = KINDS.iter().map(|k| k.1).sum();
            for _ in 0..n {
                let mut u = rng.unit() * total;
                let kind = KINDS
                    .iter()
                    .find(|(_, w)| {
                        u -= w;
                        u < 0.0
                    })
                    .map_or("locality", |k| k.0);
                let name = synthetic_name(&mut rng, kind);
                let (lat, lon) = synthetic_point(&mut rng);
                g.add(&name, kind, lat, lon).unwrap();
            }
            // Fixed places to ask about.
            g.add("Mission Health", "hospital", 35.5776, -82.5490)
                .unwrap();
            g.add("Asheville", "city", 35.5951, -82.5515).unwrap();
            g.finish().unwrap();
        });
    }
    std::fs::write(
        d.join("basemap-north-america.pmtiles"),
        pmtiles::fake_header(1, 0, 13, [-170.0, 5.0, -11.0, 84.0]),
    )
    .unwrap();
    std::fs::write(
        d.join("region-north-america.json"),
        format!(
            r#"{{"name":"North America","schema":"protomaps","boxes":{},"safety_pois":false}}"#,
            serde_json::to_string(&na_boxes()).unwrap()
        ),
    )
    .unwrap();
    println!(
        "gazetteer file: {:.1} MB",
        std::fs::metadata(&gz).unwrap().len() as f64 / 1e6
    );
    let maps = timed("Maps::open", || Maps::open(d).unwrap());
    let spots = [
        ("Asheville", 35.6, -82.55),
        ("Toronto", 43.65, -79.38),
        ("Mexico City", 19.43, -99.13),
        ("Fairbanks", 64.84, -147.72),
        ("Nunavut, far from places", 70.0, -95.0),
        ("Pacific, far from places", 30.0, -140.0),
    ];
    for round in ["first", "again"] {
        for (name, lat, lon) in spots {
            let s = timed(&format!("spot {name} ({round})"), || {
                maps.spot(lat, lon).unwrap()
            });
            assert!(!s.outside_region);
        }
    }
    for (q, lat, lon) in [
        ("hospital", 35.6, -82.55),
        ("hospital", 64.84, -147.72),
        ("creek", 35.6, -82.55),
        ("ashglen", 43.65, -79.38),
    ] {
        let hits = timed(&format!("search_near {q:?} at {lat},{lon}"), || {
            maps.search_near(q, lat, lon, 5).unwrap()
        });
        if let Some((p, km)) = hits.first() {
            println!("    first: {} ({}) {km:.1} km", p.name, p.kind);
        }
    }
    for q in ["hospital", "springfield", "ashglen creek"] {
        timed(&format!("search {q:?}"), || maps.search(q, 10).unwrap());
    }
    let out = timed("find_place hospital near Asheville", || {
        tools::execute(&maps, r#"{"query":"hospital","near":"Asheville"}"#, None)
    });
    println!("    shows: {:?}", out.show.map(|s| s.name));
}
