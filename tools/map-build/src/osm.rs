//! OSM features for the gazetteer and the overlays, read with GDAL's OSM driver
//! (`ogr2ogr` with `profile/osmconf.ini`) into GeoJSON sequences, then classified here.

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

use serde_json::{Value, json};

/// Shops OSM mappers sometimes tag `amenity=pharmacy` or `healthcare=pharmacy` that
/// sell no medicine (Buncombe County, 2026-11: "Pro-Max Tobacco and Vape").
const NOT_PHARMACY_SHOPS: &[&str] = &[
    "tobacco",
    "e-cigarette",
    "vape",
    "cannabis",
    "hemp",
    "cbd",
    "headshop",
    "alcohol",
];
const NOT_PHARMACY_WORDS: &[&str] = &[
    "tobacco",
    "vape",
    "vapor",
    "smoke shop",
    "cbd",
    "hemp",
    "kratom",
    "hookah",
    "cannabis",
    "dispensary",
];

/// A feature tagged as a pharmacy whose `shop` tag or name says it sells tobacco,
/// vapes, cannabis, or the like. The safety list ("Nearest pharmacy") must not
/// send someone there for medicine.
fn not_a_pharmacy(p: &Value) -> bool {
    let shop = p.get("shop").and_then(Value::as_str).unwrap_or("");
    if NOT_PHARMACY_SHOPS.contains(&shop) {
        return true;
    }
    let name = p
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase();
    NOT_PHARMACY_WORDS.iter().any(|w| name.contains(w))
}

/// The Prep Stick kind for an OSM feature, or `None` to skip it.
pub fn classify(p: &Value, polygon: bool) -> Option<&'static str> {
    let t = |k: &str| p.get(k).and_then(Value::as_str).unwrap_or("");
    let place = t("place");
    if !polygon || place == "city" || place == "town" {
        match place {
            "city" => return Some("city"),
            "town" => return Some("town"),
            "village" => return Some("village"),
            "hamlet" => return Some("hamlet"),
            "suburb" => return Some("suburb"),
            "neighbourhood" => return Some("neighbourhood"),
            "locality" => return Some("locality"),
            _ => {}
        }
    }
    let (amenity, healthcare, natural, man_made, emergency) = (
        t("amenity"),
        t("healthcare"),
        t("natural"),
        t("man_made"),
        t("emergency"),
    );
    if amenity == "hospital" || healthcare == "hospital" {
        return Some("hospital");
    }
    if (amenity == "pharmacy" || healthcare == "pharmacy") && !not_a_pharmacy(p) {
        return Some("pharmacy");
    }
    if amenity == "clinic" || healthcare == "clinic" {
        return Some("clinic");
    }
    // Only tags that say the water is for drinking count as drinking water. Wells,
    // tanks, and water points are "water_source": the map does not know if they are
    // safe to drink.
    let drinking_tag = t("drinking_water") == "yes";
    let water_feature = amenity == "water_point"
        || emergency == "water_tank"
        || matches!(man_made, "water_well" | "water_tap")
        || natural == "spring";
    if amenity == "drinking_water" || (drinking_tag && water_feature) {
        return Some("drinking_water");
    }
    match amenity {
        "fuel" => return Some("fuel"),
        "police" => return Some("police"),
        "fire_station" => return Some("fire_station"),
        "water_point" => return Some("water_source"),
        "shelter"
            if matches!(
                t("shelter_type"),
                "basic_hut" | "lean_to" | "weather_shelter" | "rock_shelter"
            ) =>
        {
            return Some("shelter");
        }
        _ => {}
    }
    if t("social_facility") == "shelter" {
        return Some("shelter");
    }
    // A meeting place for evacuations, not a shelter.
    if emergency == "assembly_point" {
        return Some("assembly_point");
    }
    if emergency == "water_tank" || man_made == "water_well" {
        return Some("water_source");
    }
    match natural {
        "spring" => return Some("spring"),
        "peak" if !polygon => return Some("peak"),
        "water" if polygon => return Some("water"),
        _ => {}
    }
    if polygon && t("landuse") == "reservoir" {
        return Some("water");
    }
    None
}

/// A point for a feature: the point itself, or the area-weighted centroid of a
/// polygon's outer ring (falling back to the ring's bbox centre).
pub fn representative_point(geom: &Value) -> Option<(f64, f64)> {
    let coords = &geom["coordinates"];
    match geom["type"].as_str()? {
        "Point" => Some((coords[0].as_f64()?, coords[1].as_f64()?)),
        "Polygon" => ring_centroid(coords.get(0)?),
        "MultiPolygon" => coords
            .as_array()?
            .iter()
            .filter_map(|poly| {
                let ring = poly.get(0)?;
                let c = ring_centroid(ring)?;
                Some((ring_area(ring).abs(), c))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, c)| c),
        _ => None,
    }
}

fn pts(ring: &Value) -> Vec<(f64, f64)> {
    ring.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| Some((p[0].as_f64()?, p[1].as_f64()?)))
                .collect()
        })
        .unwrap_or_default()
}

fn ring_area(ring: &Value) -> f64 {
    let p = pts(ring);
    p.windows(2)
        .map(|w| w[0].0 * w[1].1 - w[1].0 * w[0].1)
        .sum::<f64>()
        / 2.0
}

fn ring_centroid(ring: &Value) -> Option<(f64, f64)> {
    let p = pts(ring);
    if p.is_empty() {
        return None;
    }
    let a = ring_area(ring);
    if a.abs() < 1e-14 {
        let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for (x, y) in &p {
            minx = minx.min(*x);
            miny = miny.min(*y);
            maxx = maxx.max(*x);
            maxy = maxy.max(*y);
        }
        return Some(((minx + maxx) / 2.0, (miny + maxy) / 2.0));
    }
    let (mut cx, mut cy) = (0.0, 0.0);
    for w in p.windows(2) {
        let f = w[0].0 * w[1].1 - w[1].0 * w[0].1;
        cx += (w[0].0 + w[1].0) * f;
        cy += (w[0].1 + w[1].1) * f;
    }
    Some((cx / (6.0 * a), cy / (6.0 * a)))
}

/// Default name for unnamed features worth finding by kind.
pub fn fallback_name(kind: &str) -> Option<&'static str> {
    match kind {
        "drinking_water" => Some("Drinking water (as mapped)"),
        "water_source" => Some("Water source (may not be drinkable)"),
        "spring" => Some("Spring (may not be drinkable)"),
        "assembly_point" => Some("Assembly point"),
        "shelter" => Some("Shelter"),
        "fuel" => Some("Gas station"),
        "pharmacy" => Some("Pharmacy"),
        "hospital" => Some("Hospital"),
        "fire_station" => Some("Fire station"),
        "police" => Some("Police station"),
        _ => None,
    }
}

/// One classified feature.
pub struct Feature {
    pub name: String,
    pub kind: &'static str,
    pub lon: f64,
    pub lat: f64,
    pub geometry: Value,
}

/// Read a GeoJSON sequence (one feature per line, RS characters allowed).
pub fn read_seq(path: &Path, polygon: bool, mut f: impl FnMut(Feature)) -> anyhow::Result<()> {
    let file = std::fs::File::open(path)?;
    for line in BufReader::new(file).lines() {
        let line = line?;
        let line = line.trim_start_matches('\u{1e}').trim();
        if line.is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(line)?;
        let props = &v["properties"];
        let Some(kind) = classify(props, polygon) else {
            continue;
        };
        let Some((lon, lat)) = representative_point(&v["geometry"]) else {
            continue;
        };
        let name = props["name"]
            .as_str()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .or_else(|| fallback_name(kind).map(str::to_string));
        let Some(name) = name else { continue };
        f(Feature {
            name,
            kind,
            lon,
            lat,
            geometry: v["geometry"].clone(),
        });
    }
    Ok(())
}

/// Writes GeoJSON sequence files for tippecanoe.
pub struct SeqWriter(BufWriter<std::fs::File>, u64);

impl SeqWriter {
    pub fn create(path: &Path) -> anyhow::Result<Self> {
        Ok(Self(BufWriter::new(std::fs::File::create(path)?), 0))
    }
    pub fn write(&mut self, geometry: &Value, properties: Value) -> anyhow::Result<()> {
        let f = json!({ "type": "Feature", "geometry": geometry, "properties": properties });
        serde_json::to_writer(&mut self.0, &f)?;
        self.0.write_all(b"\n")?;
        self.1 += 1;
        Ok(())
    }
    pub fn write_feature(&mut self, f: &Value) -> anyhow::Result<()> {
        serde_json::to_writer(&mut self.0, f)?;
        self.0.write_all(b"\n")?;
        self.1 += 1;
        Ok(())
    }
    pub fn finish(mut self) -> anyhow::Result<u64> {
        self.0.flush()?;
        Ok(self.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_osm_tags() {
        assert_eq!(classify(&json!({"place":"town"}), false), Some("town"));
        assert_eq!(
            classify(&json!({"amenity":"hospital"}), true),
            Some("hospital")
        );
        assert_eq!(
            classify(&json!({"healthcare":"pharmacy"}), false),
            Some("pharmacy")
        );
        // A tobacco or vape shop tagged as a pharmacy is not listed as one.
        assert_eq!(
            classify(
                &json!({"amenity":"pharmacy","name":"Pro-Max Tobacco and Vape"}),
                false
            ),
            None
        );
        assert_eq!(
            classify(&json!({"healthcare":"pharmacy","shop":"e-cigarette"}), true),
            None
        );
        assert_eq!(
            classify(
                &json!({"amenity":"pharmacy","shop":"chemist","name":"CVS Pharmacy"}),
                false
            ),
            Some("pharmacy")
        );
        assert_eq!(
            classify(
                &json!({"amenity":"shelter","shelter_type":"picnic_shelter"}),
                false
            ),
            None
        );
        assert_eq!(
            classify(
                &json!({"amenity":"shelter","shelter_type":"lean_to"}),
                false
            ),
            Some("shelter")
        );
        assert_eq!(classify(&json!({"natural":"water"}), true), Some("water"));
        assert_eq!(classify(&json!({"natural":"water"}), false), None);
        // Only drinking-water tags mean drinking water.
        assert_eq!(
            classify(&json!({"amenity":"drinking_water"}), false),
            Some("drinking_water")
        );
        assert_eq!(
            classify(
                &json!({"man_made":"water_well","drinking_water":"yes"}),
                false
            ),
            Some("drinking_water")
        );
        assert_eq!(
            classify(&json!({"man_made":"water_well"}), false),
            Some("water_source")
        );
        assert_eq!(
            classify(&json!({"emergency":"water_tank"}), false),
            Some("water_source")
        );
        assert_eq!(
            classify(&json!({"amenity":"water_point"}), false),
            Some("water_source")
        );
        assert_eq!(
            classify(&json!({"natural":"spring"}), false),
            Some("spring")
        );
        // drinking_water=yes on something that is not a water feature is ignored.
        assert_eq!(
            classify(&json!({"amenity":"toilets","drinking_water":"yes"}), false),
            None
        );
        assert_eq!(
            classify(&json!({"emergency":"assembly_point"}), false),
            Some("assembly_point")
        );
        assert_eq!(fallback_name("assembly_point"), Some("Assembly point"));
        assert_eq!(
            fallback_name("water_source"),
            Some("Water source (may not be drinkable)")
        );
        assert_eq!(classify(&json!({"shop":"bakery"}), false), None);
    }

    #[test]
    fn polygon_centroid() {
        let g = json!({"type":"Polygon","coordinates":[[[0.0,0.0],[2.0,0.0],[2.0,2.0],[0.0,2.0],[0.0,0.0]]]});
        assert_eq!(representative_point(&g), Some((1.0, 1.0)));
        let g = json!({"type":"MultiPolygon","coordinates":[
            [[[0.0,0.0],[1.0,0.0],[1.0,1.0],[0.0,0.0]]],
            [[[10.0,10.0],[14.0,10.0],[14.0,14.0],[10.0,14.0],[10.0,10.0]]]]});
        assert_eq!(representative_point(&g), Some((12.0, 12.0)));
    }
}
