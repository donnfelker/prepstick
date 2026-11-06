//! Terrain-RGB raster tiles from a DEM, written to MBTiles and converted to PMTiles.
//!
//! For each zoom, `gdalwarp` resamples the DEM to Web Mercator on the exact pixel
//! grid of that zoom's 256 px tiles (one window of up to [`WINDOW`]×[`WINDOW`] tiles
//! at a time, so memory stays bounded for big regions). Each tile is encoded as
//! Mapbox Terrain-RGB: `height = -10000 + (R*65536 + G*256 + B) * 0.1`. Heights are
//! rounded to whole metres first, which leaves the encoding unchanged but makes the
//! PNGs compress much better. Gaps (outside the DEM) are filled with the mean of
//! the window so the hillshade shows no -10 km cliff.

use std::f64::consts::PI;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, bail};
use rusqlite::{Connection, params};

use crate::{Bbox, run};

pub const TILE: usize = 256;
/// Tiles per side per gdalwarp call.
const WINDOW: u32 = 16;
const ORIGIN: f64 = 20_037_508.342_789_244;
const NODATA: f32 = -9999.0;

pub fn lon_to_x(lon: f64, z: u8) -> u32 {
    let n = f64::from(1u32 << z);
    (((lon + 180.0) / 360.0 * n).floor() as i64).clamp(0, n as i64 - 1) as u32
}

pub fn lat_to_y(lat: f64, z: u8) -> u32 {
    let n = f64::from(1u32 << z);
    let r = lat.to_radians();
    let y = (1.0 - (r.tan() + 1.0 / r.cos()).ln() / PI) / 2.0 * n;
    (y.floor() as i64).clamp(0, n as i64 - 1) as u32
}

/// Web Mercator extent of tile (x, y) at zoom z: (minx, miny, maxx, maxy).
pub fn tile_extent(x: u32, y: u32, z: u8) -> (f64, f64, f64, f64) {
    let size = 2.0 * ORIGIN / f64::from(1u32 << z);
    let minx = f64::from(x) * size - ORIGIN;
    let maxy = ORIGIN - f64::from(y) * size;
    (minx, maxy - size, minx + size, maxy)
}

/// Terrain-RGB pixel for a height in metres.
pub fn encode(h: f32) -> [u8; 3] {
    let v = ((f64::from(h).round() + 10000.0) * 10.0)
        .round()
        .clamp(0.0, 16_777_215.0) as u32;
    [(v >> 16) as u8, (v >> 8 & 0xff) as u8, (v & 0xff) as u8]
}

#[cfg(test)]
pub fn decode(p: [u8; 3]) -> f64 {
    -10000.0 + (f64::from(p[0]) * 65536.0 + f64::from(p[1]) * 256.0 + f64::from(p[2])) * 0.1
}

fn png_bytes(pixels: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, TILE as u32, TILE as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::High);
        let mut w = enc.write_header()?;
        w.write_image_data(pixels)?;
    }
    Ok(out)
}

pub struct Stats {
    pub tiles: u64,
}

/// Build `out` (MBTiles) from `dem` for zooms `min_zoom..=max_zoom`.
pub fn build_mbtiles(
    dem: &Path,
    bbox: Bbox,
    min_zoom: u8,
    max_zoom: u8,
    work: &Path,
    out: &Path,
    attribution: &str,
) -> anyhow::Result<Stats> {
    if out.exists() {
        std::fs::remove_file(out)?;
    }
    let db = Connection::open(out)?;
    db.execute_batch(
        "PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF;
         CREATE TABLE metadata (name TEXT, value TEXT);
         CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB);
         CREATE UNIQUE INDEX tile_index ON tiles (zoom_level, tile_column, tile_row);
         BEGIN;",
    )?;
    for (k, v) in [
        ("name", "Prep Stick elevation (Terrain-RGB)".to_string()),
        ("format", "png".to_string()),
        ("type", "baselayer".to_string()),
        ("encoding", "mapbox".to_string()),
        ("minzoom", min_zoom.to_string()),
        ("maxzoom", max_zoom.to_string()),
        (
            "bounds",
            format!("{},{},{},{}", bbox.w, bbox.s, bbox.e, bbox.n),
        ),
        (
            "center",
            format!(
                "{},{},{}",
                (bbox.w + bbox.e) / 2.0,
                (bbox.s + bbox.n) / 2.0,
                max_zoom.min(10)
            ),
        ),
        ("attribution", attribution.to_string()),
    ] {
        db.execute("INSERT INTO metadata VALUES (?1, ?2)", params![k, v])?;
    }

    let raw = work.join("terrain-window.bin");
    let mut tiles = 0u64;
    for z in min_zoom..=max_zoom {
        let (x0, x1) = (lon_to_x(bbox.w, z), lon_to_x(bbox.e, z));
        let (y0, y1) = (lat_to_y(bbox.n, z), lat_to_y(bbox.s, z));
        let mut wx = x0;
        while wx <= x1 {
            let wx1 = (wx + WINDOW - 1).min(x1);
            let mut wy = y0;
            while wy <= y1 {
                let wy1 = (wy + WINDOW - 1).min(y1);
                tiles += window(&db, dem, &raw, z, (wx, wy, wx1, wy1))?;
                wy = wy1 + 1;
            }
            wx = wx1 + 1;
        }
        eprintln!("  terrain z{z}: {} tiles so far", tiles);
    }
    let _ = std::fs::remove_file(&raw);
    let _ = std::fs::remove_file(raw.with_extension("hdr"));
    let _ = std::fs::remove_file(raw.with_extension("bin.aux.xml"));
    db.execute_batch("COMMIT;")?;
    Ok(Stats { tiles })
}

fn window(
    db: &Connection,
    dem: &Path,
    raw: &Path,
    z: u8,
    (x0, y0, x1, y1): (u32, u32, u32, u32),
) -> anyhow::Result<u64> {
    let (minx, _, _, maxy) = tile_extent(x0, y0, z);
    let (_, miny, maxx, _) = tile_extent(x1, y1, z);
    let (tw, th) = ((x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize);
    let (w, h) = (tw * TILE, th * TILE);
    // Bilinear at full detail, average when shrinking.
    let resample = if z >= 12 { "bilinear" } else { "average" };
    run(Command::new("gdalwarp")
        .args(["-q", "-overwrite", "-t_srs", "EPSG:3857", "-r", resample])
        .args([
            "-of",
            "ENVI",
            "-ot",
            "Float32",
            "-dstnodata",
            &NODATA.to_string(),
        ])
        .arg("-te")
        .args([minx, miny, maxx, maxy].map(|v| format!("{v:.6}")))
        .arg("-ts")
        .args([w.to_string(), h.to_string()])
        .arg(dem)
        .arg(raw))
    .context("gdalwarp terrain window")?;
    let bytes = std::fs::read(raw)?;
    if bytes.len() != w * h * 4 {
        bail!(
            "gdalwarp wrote {} bytes, expected {}",
            bytes.len(),
            w * h * 4
        );
    }
    let data: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect();
    let valid = |v: f32| v.is_finite() && v > -1000.0;
    let (sum, n) = data
        .iter()
        .filter(|v| valid(**v))
        .fold((0f64, 0u64), |(s, n), v| (s + f64::from(*v), n + 1));
    if n == 0 {
        return Ok(0);
    }
    let fill = (sum / n as f64) as f32;
    let mut written = 0;
    let mut px = vec![0u8; TILE * TILE * 3];
    let mut stmt = db.prepare_cached(
        "INSERT OR REPLACE INTO tiles (zoom_level, tile_column, tile_row, tile_data) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for ty in 0..th {
        for tx in 0..tw {
            let mut any = false;
            for row in 0..TILE {
                let src = (ty * TILE + row) * w + tx * TILE;
                for col in 0..TILE {
                    let v = data[src + col];
                    let v = if valid(v) {
                        any = true;
                        v
                    } else {
                        fill
                    };
                    let p = encode(v);
                    let o = (row * TILE + col) * 3;
                    px[o..o + 3].copy_from_slice(&p);
                }
            }
            if !any {
                continue;
            }
            let (x, y) = (x0 + tx as u32, y0 + ty as u32);
            let tms_y = (1u32 << z) - 1 - y;
            stmt.execute(params![z, x, tms_y, png_bytes(&px)?])?;
            written += 1;
        }
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_rgb_round_trips_whole_metres() {
        for h in [-400.0f32, 0.0, 267.4, 2036.9, 8848.0] {
            assert!(
                (decode(encode(h)) - f64::from(h).round()).abs() < 0.05,
                "{h}"
            );
        }
        assert_eq!(encode(0.0), [1, 134, 160]);
    }

    #[test]
    fn tile_math_matches_known_tiles() {
        // Asheville at z13.
        assert_eq!(lon_to_x(-82.5515, 13), 2217);
        assert_eq!(lat_to_y(35.5951, 13), 3228);
        let (minx, miny, maxx, maxy) = tile_extent(0, 0, 0);
        assert!((minx + ORIGIN).abs() < 1e-6 && (maxy - ORIGIN).abs() < 1e-6);
        assert!((maxx - ORIGIN).abs() < 1e-6 && (miny + ORIGIN).abs() < 1e-6);
    }
}
