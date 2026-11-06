//! Reads the fixed 127-byte PMTiles v3 header. Tiles themselves are read by the
//! browser (the `pmtiles` npm package) through HTTP range requests; the server only
//! needs zoom range, bounds, and tile type to describe a layer.

use std::io::Read;
use std::path::Path;

use serde::Serialize;

pub const HEADER_LEN: usize = 127;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Header {
    pub min_zoom: u8,
    pub max_zoom: u8,
    /// `[west, south, east, north]` in degrees.
    pub bounds: [f64; 4],
    /// `[lon, lat, zoom]`.
    pub center: [f64; 3],
    /// `mvt`, `png`, `jpeg`, `webp`, `avif`, or `unknown`.
    pub tile_type: &'static str,
}

fn tile_type(b: u8) -> &'static str {
    match b {
        1 => "mvt",
        2 => "png",
        3 => "jpeg",
        4 => "webp",
        5 => "avif",
        _ => "unknown",
    }
}

fn i32_at(b: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Parse a header from the first [`HEADER_LEN`] bytes of a file.
pub fn parse_header(b: &[u8]) -> anyhow::Result<Header> {
    anyhow::ensure!(b.len() >= HEADER_LEN, "file is too short for PMTiles");
    anyhow::ensure!(&b[0..7] == b"PMTiles", "not a PMTiles file");
    anyhow::ensure!(b[7] == 3, "PMTiles version {} is not supported", b[7]);
    let e7 = |at| f64::from(i32_at(b, at)) / 10_000_000.0;
    Ok(Header {
        tile_type: tile_type(b[99]),
        min_zoom: b[100],
        max_zoom: b[101],
        bounds: [e7(102), e7(106), e7(110), e7(114)],
        center: [e7(119), e7(123), f64::from(b[118])],
    })
}

pub fn read_header(path: &Path) -> anyhow::Result<Header> {
    let mut f = std::fs::File::open(path)?;
    let mut buf = [0u8; HEADER_LEN];
    f.read_exact(&mut buf)?;
    parse_header(&buf)
}

/// Build a header (tests and fixtures only; real files come from Planetiler,
/// tippecanoe, and `pmtiles convert`).
pub fn fake_header(tile: u8, min_zoom: u8, max_zoom: u8, bounds: [f64; 4]) -> Vec<u8> {
    let mut b = vec![0u8; HEADER_LEN];
    b[0..7].copy_from_slice(b"PMTiles");
    b[7] = 3;
    b[99] = tile;
    b[100] = min_zoom;
    b[101] = max_zoom;
    let put = |b: &mut Vec<u8>, at: usize, v: f64| {
        b[at..at + 4].copy_from_slice(&((v * 10_000_000.0).round() as i32).to_le_bytes());
    };
    put(&mut b, 102, bounds[0]);
    put(&mut b, 106, bounds[1]);
    put(&mut b, 110, bounds[2]);
    put(&mut b, 114, bounds[3]);
    b[118] = min_zoom.max(8);
    put(&mut b, 119, (bounds[0] + bounds[2]) / 2.0);
    put(&mut b, 123, (bounds[1] + bounds[3]) / 2.0);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_a_header() {
        let b = fake_header(1, 0, 13, [-82.9, 35.4, -82.2, 35.9]);
        let h = parse_header(&b).unwrap();
        assert_eq!(h.tile_type, "mvt");
        assert_eq!((h.min_zoom, h.max_zoom), (0, 13));
        assert!((h.bounds[0] + 82.9).abs() < 1e-6);
        assert!((h.center[1] - 35.65).abs() < 1e-6);
    }

    #[test]
    fn rejects_other_files() {
        assert!(parse_header(&[0u8; 200]).is_err());
        assert!(parse_header(b"PMTiles").is_err());
    }
}
