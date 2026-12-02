//! Step `roads`: the road graph for offline directions.
//!
//! `osmium tags-filter` keeps ways tagged `highway`, `osmium add-locations-to-ways`
//! writes them as OPL text with each node's location inline, and this module reads
//! that text into [`prepstick_maps::roads::RoadBuilder`], which splits ways at
//! junctions, prepares the car and foot contraction hierarchies, and serializes the
//! graph to `roads-<region>.bin`.

use std::io::BufRead;
use std::path::Path;

use prepstick_maps::roads::{BuildStats, RoadBuilder};

/// Decode OPL escapes: `%20%` is U+0020, `%2c%` a comma.
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) => {
                match u32::from_str_radix(&after[..j], 16)
                    .ok()
                    .and_then(char::from_u32)
                {
                    Some(c) => out.push(c),
                    None => out.push_str(&rest[i..i + j + 2]),
                }
                rest = &after[j + 1..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Tags as key, value pairs.
pub type Tags = Vec<(String, String)>;
/// Nodes as (id, lat, lon).
pub type Nodes = Vec<(i64, f64, f64)>;

/// One OPL way line: tags and nodes with locations. `None` for other lines.
pub fn parse_way(line: &str) -> Option<(Tags, Nodes)> {
    if !line.starts_with('w') {
        return None;
    }
    let mut tags = Vec::new();
    let mut nodes = Vec::new();
    for field in line.split(' ') {
        if let Some(t) = field.strip_prefix('T') {
            for kv in t.split(',').filter(|kv| !kv.is_empty()) {
                if let Some((k, v)) = kv.split_once('=') {
                    tags.push((unescape(k), unescape(v)));
                }
            }
        } else if let Some(n) = field.strip_prefix('N') {
            for node in n.split(',').filter(|n| !n.is_empty()) {
                // n123x-82.5y35.5; a node without a location is "n123x y" or "n123".
                let Some(body) = node.strip_prefix('n') else {
                    continue;
                };
                let Some((id, loc)) = body.split_once('x') else {
                    continue;
                };
                let Some((x, y)) = loc.split_once('y') else {
                    continue;
                };
                if let (Ok(id), Ok(lon), Ok(lat)) =
                    (id.parse::<i64>(), x.parse::<f64>(), y.parse::<f64>())
                {
                    nodes.push((id, lat, lon));
                }
            }
        }
    }
    Some((tags, nodes))
}

/// The whole step: highway ways from `pbf` (osmium, through files in `work`), the
/// graph built and written to `out` through a `.part` file. Shared by the topo
/// regions and the region add-ons.
pub fn build_file(
    pbf: &Path,
    work: &Path,
    bounds: [f64; 4],
    out: &Path,
) -> anyhow::Result<BuildStats> {
    let ways = work.join("roads.osm.pbf");
    crate::run(
        std::process::Command::new("osmium")
            .args(["tags-filter", "--overwrite", "-o"])
            .arg(&ways)
            .arg(pbf)
            .arg("w/highway"),
    )?;
    let opl = work.join("roads.opl");
    crate::run(
        std::process::Command::new("osmium")
            .args([
                "add-locations-to-ways",
                "--overwrite",
                "--ignore-missing-nodes",
                "-f",
                "opl",
                "-o",
            ])
            .arg(&opl)
            .arg(&ways),
    )?;
    let built = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let (bytes, stats) = build_from_opl(&opl, bounds, &built)?;
    let tmp = out.with_extension("bin.part");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, out)?;
    let _ = std::fs::remove_file(&opl);
    eprintln!("  road graph: {}", serde_json::to_string(&stats)?);
    Ok(stats)
}

/// One line for the build notes.
pub fn describe(stats: &BuildStats) -> String {
    format!(
        "{} junctions, {} edges ({} car, {} foot), contraction hierarchies prepared in {:.1}s, {:.1} MB",
        stats.nodes,
        stats.edges,
        stats.car_edges,
        stats.foot_edges,
        stats.prepare_secs,
        stats.bytes as f64 / 1e6
    )
}

/// Read an OPL file of highway ways and build the graph file bytes.
pub fn build_from_opl(
    opl: &Path,
    bounds: [f64; 4],
    built: &str,
) -> anyhow::Result<(Vec<u8>, BuildStats)> {
    let f = std::io::BufReader::with_capacity(1 << 20, std::fs::File::open(opl)?);
    let mut b = RoadBuilder::new();
    for line in f.lines() {
        let line = line?;
        if let Some((tags, nodes)) = parse_way(&line) {
            b.add_way(&tags, &nodes);
        }
    }
    b.finish(bounds, built)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opl_escapes() {
        assert_eq!(unescape("Major%20%Mountain%20%Road"), "Major Mountain Road");
        assert_eq!(unescape("Buncombe%2c%%20%NC"), "Buncombe, NC");
        assert_eq!(unescape("caf%e9%"), "café");
        assert_eq!(unescape("100%"), "100%");
        assert_eq!(unescape("plain"), "plain");
    }

    #[test]
    fn parses_way_lines() {
        let line = "w16416550 v7 dV c0 t2022-10-03T13:52:03Z i0 u Thighway=unclassified,name=Major%20%Mountain%20%Road,tiger:county=Buncombe%2c%%20%NC Nn169450910x-82.2315571y35.5341416,n169450913x-82.231523y35.534297,n5x y";
        let (tags, nodes) = parse_way(line).unwrap();
        assert!(tags.contains(&("highway".into(), "unclassified".into())));
        assert!(tags.contains(&("name".into(), "Major Mountain Road".into())));
        assert!(tags.contains(&("tiger:county".into(), "Buncombe, NC".into())));
        assert_eq!(nodes.len(), 2, "the node without a location is skipped");
        assert_eq!(nodes[0], (169450910, 35.5341416, -82.2315571));
        assert!(parse_way("n1 v1 dV c0 t i0 u T x-82 y35").is_none());
    }

    #[test]
    fn builds_a_graph_from_opl() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("roads.opl");
        std::fs::write(
            &p,
            "w1 v1 dV c0 t i0 u Thighway=residential,name=Main%20%Street Nn1x-82.55y35.6,n2x-82.54y35.6,n3x-82.53y35.6\n\
             w2 v1 dV c0 t i0 u Thighway=residential,name=Second%20%Street Nn2x-82.54y35.6,n4x-82.54y35.61\n\
             w3 v1 dV c0 t i0 u Tbuilding=yes Nn1x-82.55y35.6,n2x-82.54y35.6\n\
             n9 v1 dV c0 t i0 u Thighway=traffic_signals x-82.54 y35.6\n",
        )
        .unwrap();
        let (bytes, stats) = build_from_opl(&p, [-82.6, 35.5, -82.5, 35.7], "2026-11-14").unwrap();
        assert_eq!(stats.ways, 2);
        assert_eq!(stats.nodes, 4);
        assert_eq!(stats.edges, 3);
        let g = prepstick_maps::roads::RoadGraph::from_bytes(&bytes).unwrap();
        let r = g
            .route(
                (35.6, -82.549),
                (35.609, -82.54),
                prepstick_maps::roads::Profile::Car,
            )
            .unwrap();
        let roads: Vec<&str> = r.steps.iter().map(|s| s.road.as_str()).collect();
        assert_eq!(roads, ["Main Street", "Second Street", ""]);
        assert_eq!(r.steps[1].instruction, "Turn left onto Second Street");
    }
}
