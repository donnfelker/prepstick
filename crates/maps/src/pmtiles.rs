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

// ---------- directories ----------
//
// The app never reads these: the browser does. `map-build` checks a cut archive
// with [`check_archive`], and the tile benchmark (`crates/server/examples/
// maps_bench.rs`) finds tiles with [`lookup`] as the browser would.

/// Where the parts of an archive are, from the header.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Layout {
    pub root_offset: u64,
    pub root_length: u64,
    pub metadata_offset: u64,
    pub metadata_length: u64,
    pub leaves_offset: u64,
    pub leaves_length: u64,
    pub data_offset: u64,
    pub data_length: u64,
    /// 0 when the writer did not count them.
    pub addressed_tiles: u64,
    pub tile_entries: u64,
    pub tile_contents: u64,
    pub clustered: bool,
    /// Directory compression: 0 unknown, 1 none, 2 gzip, 3 brotli, 4 zstd.
    pub internal_compression: u8,
    pub tile_compression: u8,
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

/// The section offsets and counts of a header.
pub fn parse_layout(b: &[u8]) -> anyhow::Result<Layout> {
    parse_header(b)?;
    Ok(Layout {
        root_offset: u64_at(b, 8),
        root_length: u64_at(b, 16),
        metadata_offset: u64_at(b, 24),
        metadata_length: u64_at(b, 32),
        leaves_offset: u64_at(b, 40),
        leaves_length: u64_at(b, 48),
        data_offset: u64_at(b, 56),
        data_length: u64_at(b, 64),
        addressed_tiles: u64_at(b, 72),
        tile_entries: u64_at(b, 80),
        tile_contents: u64_at(b, 88),
        clustered: b[96] == 1,
        internal_compression: b[97],
        tile_compression: b[98],
    })
}

/// A directory entry: a run of tiles in the tile data, or (`run_length` 0) a leaf
/// directory in the leaf section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub tile_id: u64,
    /// From the start of the tile data (tiles) or the leaf section (leaves).
    pub offset: u64,
    pub length: u32,
    pub run_length: u32,
}

impl Entry {
    pub fn is_leaf(&self) -> bool {
        self.run_length == 0
    }
}

fn varint(b: &[u8], pos: &mut usize) -> anyhow::Result<u64> {
    let mut v = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *b
            .get(*pos)
            .ok_or_else(|| anyhow::anyhow!("directory ends inside a number"))?;
        *pos += 1;
        anyhow::ensure!(shift < 64, "number in directory is too long");
        v |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(v);
        }
        shift += 7;
    }
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Decode a directory (already decompressed).
pub fn decode_directory(b: &[u8]) -> anyhow::Result<Vec<Entry>> {
    let mut pos = 0;
    let n = usize::try_from(varint(b, &mut pos)?)?;
    // Every entry takes at least four bytes.
    anyhow::ensure!(n <= b.len() / 4 + 1, "directory claims {n} entries");
    let mut out = vec![
        Entry {
            tile_id: 0,
            offset: 0,
            length: 0,
            run_length: 0,
        };
        n
    ];
    let mut id = 0u64;
    for e in out.iter_mut() {
        id = id
            .checked_add(varint(b, &mut pos)?)
            .ok_or_else(|| anyhow::anyhow!("tile id overflows"))?;
        e.tile_id = id;
    }
    for e in out.iter_mut() {
        e.run_length = u32::try_from(varint(b, &mut pos)?)?;
    }
    for e in out.iter_mut() {
        e.length = u32::try_from(varint(b, &mut pos)?)?;
    }
    for i in 0..n {
        let v = varint(b, &mut pos)?;
        out[i].offset = if v == 0 {
            anyhow::ensure!(i > 0, "first entry has no offset");
            out[i - 1].offset + u64::from(out[i - 1].length)
        } else {
            v - 1
        };
    }
    Ok(out)
}

/// Encode a directory, uncompressed (tests and fixtures).
pub fn encode_directory(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    put_varint(&mut out, entries.len() as u64);
    let mut last = 0;
    for e in entries {
        put_varint(&mut out, e.tile_id - last);
        last = e.tile_id;
    }
    for e in entries {
        put_varint(&mut out, u64::from(e.run_length));
    }
    for e in entries {
        put_varint(&mut out, u64::from(e.length));
    }
    for (i, e) in entries.iter().enumerate() {
        let follows = i > 0 && e.offset == entries[i - 1].offset + u64::from(entries[i - 1].length);
        put_varint(&mut out, if follows { 0 } else { e.offset + 1 });
    }
    out
}

/// Undo a directory's compression (none or gzip; the Protomaps builds use gzip).
pub fn decompress(b: &[u8], compression: u8) -> anyhow::Result<Vec<u8>> {
    match compression {
        0 | 1 => Ok(b.to_vec()),
        2 => {
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(b).read_to_end(&mut out)?;
            Ok(out)
        }
        other => anyhow::bail!("directory compression {other} is not supported"),
    }
}

/// The tile id of `z/x/y`: tiles of lower zooms first, then a Hilbert curve.
/// `x` and `y` are below `2^z`.
pub fn zxy_to_tile_id(z: u8, x: u32, y: u32) -> u64 {
    let n = 1u64 << z;
    let base = (n * n - 1) / 3;
    let (mut x, mut y) = (u64::from(x), u64::from(y));
    let mut d = 0u64;
    let mut s = n / 2;
    while s > 0 {
        let rx = u64::from(x & s != 0);
        let ry = u64::from(y & s != 0);
        d += s * s * ((3 * rx) ^ ry);
        if ry == 0 {
            if rx == 1 {
                x = (n - 1).wrapping_sub(x);
                y = (n - 1).wrapping_sub(y);
            }
            std::mem::swap(&mut x, &mut y);
        }
        s /= 2;
    }
    base + d
}

/// The entry holding `tile_id`: the last with an id at or below it, when it is a
/// leaf or its run reaches the tile.
pub fn find_entry(entries: &[Entry], tile_id: u64) -> Option<&Entry> {
    let i = entries.partition_point(|e| e.tile_id <= tile_id);
    let e = entries.get(i.checked_sub(1)?)?;
    (e.is_leaf() || tile_id - e.tile_id < u64::from(e.run_length)).then_some(e)
}

/// One step of finding a tile: what a directory says about `tile_id`, with
/// offsets from the start of the file. Start at the root directory and follow
/// [`Lookup::Leaf`] until a tile or [`Lookup::Missing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// The tile's bytes: `(offset, length)`.
    Tile(u64, u64),
    /// Look in this leaf directory next: `(offset, length)`.
    Leaf(u64, u64),
    /// The archive has no such tile.
    Missing,
}

pub fn lookup(layout: &Layout, dir: &[Entry], tile_id: u64) -> Lookup {
    match find_entry(dir, tile_id) {
        None => Lookup::Missing,
        Some(e) if e.is_leaf() => {
            Lookup::Leaf(layout.leaves_offset + e.offset, u64::from(e.length))
        }
        Some(e) => Lookup::Tile(layout.data_offset + e.offset, u64::from(e.length)),
    }
}

/// What [`check_archive`] found.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ArchiveCheck {
    pub header: Header,
    pub layout: Layout,
    pub file_bytes: u64,
    pub leaf_directories: u64,
    /// Entries in the biggest leaf directory, and its size decompressed.
    pub largest_leaf_entries: usize,
    pub largest_leaf_bytes: usize,
    pub tile_entries: u64,
    pub addressed_tiles: u64,
    /// Bytes read from the file: the header and the directories, no tile data.
    pub bytes_read: u64,
}

/// Read every directory of an archive (no tile data) and check that each entry
/// lies inside its section of the file and that the counts match the header:
/// a cut that was cut short or damaged fails here instead of on a stick.
pub fn check_archive(path: &Path) -> anyhow::Result<ArchiveCheck> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let file_bytes = f.metadata()?.len();
    let mut bytes_read = 0u64;
    let mut read = |offset: u64, length: u64| -> anyhow::Result<Vec<u8>> {
        anyhow::ensure!(
            offset
                .checked_add(length)
                .is_some_and(|end| end <= file_bytes),
            "bytes {offset} to {} are past the end of the file ({file_bytes} bytes)",
            offset.saturating_add(length)
        );
        f.seek(SeekFrom::Start(offset))?;
        let mut buf = vec![0u8; usize::try_from(length)?];
        f.read_exact(&mut buf)?;
        bytes_read += length;
        Ok(buf)
    };
    let head = read(0, HEADER_LEN as u64)?;
    let header = parse_header(&head)?;
    let layout = parse_layout(&head)?;
    let inside = |at: u64, len: u64, start: u64, size: u64| {
        at >= start && at.checked_add(len).is_some_and(|end| end <= start + size)
    };
    let mut check = ArchiveCheck {
        header,
        layout,
        file_bytes,
        leaf_directories: 0,
        largest_leaf_entries: 0,
        largest_leaf_bytes: 0,
        tile_entries: 0,
        addressed_tiles: 0,
        bytes_read: 0,
    };
    let mut pending = vec![(layout.root_offset, layout.root_length, true)];
    while let Some((offset, length, is_root)) = pending.pop() {
        let raw = decompress(&read(offset, length)?, layout.internal_compression)?;
        let entries = decode_directory(&raw)?;
        anyhow::ensure!(!entries.is_empty(), "empty directory at byte {offset}");
        if !is_root {
            check.leaf_directories += 1;
            check.largest_leaf_entries = check.largest_leaf_entries.max(entries.len());
            check.largest_leaf_bytes = check.largest_leaf_bytes.max(raw.len());
        }
        for e in &entries {
            let (at, len) = (e.offset, u64::from(e.length));
            if e.is_leaf() {
                anyhow::ensure!(
                    inside(
                        layout.leaves_offset + at,
                        len,
                        layout.leaves_offset,
                        layout.leaves_length
                    ),
                    "leaf directory for tile {} is outside the leaf section",
                    e.tile_id
                );
                pending.push((layout.leaves_offset + at, len, false));
            } else {
                anyhow::ensure!(
                    inside(
                        layout.data_offset + at,
                        len,
                        layout.data_offset,
                        layout.data_length
                    ),
                    "tile {} is outside the tile data",
                    e.tile_id
                );
                check.tile_entries += 1;
                check.addressed_tiles += u64::from(e.run_length);
            }
        }
    }
    anyhow::ensure!(
        layout.data_offset.saturating_add(layout.data_length) <= file_bytes,
        "the tile data runs past the end of the file"
    );
    for (what, header_count, found) in [
        ("tile entries", layout.tile_entries, check.tile_entries),
        (
            "addressed tiles",
            layout.addressed_tiles,
            check.addressed_tiles,
        ),
    ] {
        // 0 in the header means "not counted".
        anyhow::ensure!(
            header_count == 0 || header_count == found,
            "the header says {header_count} {what}, the directories hold {found}"
        );
    }
    check.bytes_read = bytes_read;
    Ok(check)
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

    #[test]
    fn tile_ids_follow_the_spec() {
        // The examples in the PMTiles v3 spec.
        assert_eq!(zxy_to_tile_id(0, 0, 0), 0);
        assert_eq!(zxy_to_tile_id(1, 0, 0), 1);
        assert_eq!(zxy_to_tile_id(1, 0, 1), 2);
        assert_eq!(zxy_to_tile_id(1, 1, 1), 3);
        assert_eq!(zxy_to_tile_id(1, 1, 0), 4);
        assert_eq!(zxy_to_tile_id(2, 0, 0), 5);
        assert_eq!(zxy_to_tile_id(12, 3423, 1763), 19_078_479);
        // Every tile of a zoom gets its own id, in that zoom's range.
        for z in 0..5u8 {
            let n = 1u32 << z;
            let mut ids: Vec<u64> = (0..n)
                .flat_map(|x| (0..n).map(move |y| zxy_to_tile_id(z, x, y)))
                .collect();
            ids.sort_unstable();
            let first = zxy_to_tile_id(z, 0, 0);
            assert_eq!(ids, (first..first + u64::from(n * n)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn directories_round_trip() {
        let entries = vec![
            Entry {
                tile_id: 0,
                offset: 0,
                length: 10,
                run_length: 1,
            },
            // Right after the one before: stored as offset 0.
            Entry {
                tile_id: 1,
                offset: 10,
                length: 20,
                run_length: 3,
            },
            Entry {
                tile_id: 9,
                offset: 5_000_000_000,
                length: 7,
                run_length: 1,
            },
            Entry {
                tile_id: 400,
                offset: 123,
                length: 99,
                run_length: 0,
            },
        ];
        let b = encode_directory(&entries);
        assert_eq!(decode_directory(&b).unwrap(), entries);
        assert!(decode_directory(&b[..b.len() - 1]).is_err());
        assert_eq!(find_entry(&entries, 2).unwrap().tile_id, 1);
        assert_eq!(find_entry(&entries, 3).unwrap().tile_id, 1);
        assert!(find_entry(&entries, 4).is_none(), "past the run");
        assert_eq!(find_entry(&entries, 1000).unwrap().tile_id, 400, "a leaf");
    }

    fn gzip(b: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(b).unwrap();
        e.finish().unwrap()
    }

    type Zxy = (u8, u32, u32);

    /// An archive with the tiles in one leaf directory, the tile data starting
    /// at `data_offset` (a hole before it when it is far out).
    fn write_archive(path: &Path, tiles: &[(Zxy, &[u8])], data_offset: u64) {
        use std::io::{Seek, SeekFrom, Write};
        let mut sorted: Vec<(u64, &[u8])> = tiles
            .iter()
            .map(|((z, x, y), b)| (zxy_to_tile_id(*z, *x, *y), *b))
            .collect();
        sorted.sort();
        let mut data = Vec::new();
        let mut leaf = Vec::new();
        for (id, b) in &sorted {
            leaf.push(Entry {
                tile_id: *id,
                offset: data.len() as u64,
                length: b.len() as u32,
                run_length: 1,
            });
            data.extend_from_slice(b);
        }
        let leaf = gzip(&encode_directory(&leaf));
        let root = gzip(&encode_directory(&[Entry {
            tile_id: sorted[0].0,
            offset: 0,
            length: leaf.len() as u32,
            run_length: 0,
        }]));
        let mut h = fake_header(1, 0, 13, [-170.0, 5.0, -11.0, 84.0]);
        let root_offset = HEADER_LEN as u64;
        let leaves_offset = root_offset + root.len() as u64;
        for (at, v) in [
            (8, root_offset),
            (16, root.len() as u64),
            (24, leaves_offset + leaf.len() as u64),
            (32, 0),
            (40, leaves_offset),
            (48, leaf.len() as u64),
            (56, data_offset),
            (64, data.len() as u64),
            (72, sorted.len() as u64),
            (80, sorted.len() as u64),
            (88, sorted.len() as u64),
        ] {
            h[at..at + 8].copy_from_slice(&u64::to_le_bytes(v));
        }
        h[96] = 1;
        h[97] = 2;
        h[98] = 2;
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(&h).unwrap();
        f.write_all(&root).unwrap();
        f.write_all(&leaf).unwrap();
        f.seek(SeekFrom::Start(data_offset)).unwrap();
        f.write_all(&data).unwrap();
    }

    fn read_leaf(path: &Path, layout: &Layout, offset: u64, length: u64) -> Vec<Entry> {
        use std::io::{Seek, SeekFrom};
        let mut f = std::fs::File::open(path).unwrap();
        f.seek(SeekFrom::Start(offset)).unwrap();
        let mut b = vec![0u8; length as usize];
        f.read_exact(&mut b).unwrap();
        decode_directory(&decompress(&b, layout.internal_compression).unwrap()).unwrap()
    }

    fn archive_is_read_by_its_directories(data_offset: u64) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("basemap-na.pmtiles");
        let tiles: [(Zxy, &[u8]); 4] = [
            ((0, 0, 0), b"world"),
            ((4, 4, 5), b"continent"),
            ((13, 2287, 2993), b"toronto"),
            ((13, 2288, 2993), b"toronto east"),
        ];
        write_archive(&path, &tiles, data_offset);
        let c = check_archive(&path).unwrap();
        assert_eq!((c.tile_entries, c.addressed_tiles), (4, 4));
        assert_eq!((c.leaf_directories, c.largest_leaf_entries), (1, 4));
        assert_eq!(c.header.max_zoom, 13);
        // The header and the directories only.
        assert!(c.bytes_read < 400, "{}", c.bytes_read);

        let mut head = vec![0u8; 16384.min(c.file_bytes as usize)];
        std::fs::File::open(&path)
            .unwrap()
            .read_exact(&mut head)
            .unwrap();
        let layout = parse_layout(&head).unwrap();
        let root_bytes = &head[layout.root_offset as usize..][..layout.root_length as usize];
        let root = decode_directory(&decompress(root_bytes, layout.internal_compression).unwrap())
            .unwrap();
        let mut leaves_read = 0;
        let mut find = |id: u64| -> Option<(u64, u64)> {
            let mut dir = root.clone();
            loop {
                match lookup(&layout, &dir, id) {
                    Lookup::Tile(at, len) => return Some((at, len)),
                    Lookup::Missing => return None,
                    Lookup::Leaf(at, len) => {
                        leaves_read += 1;
                        dir = read_leaf(&path, &layout, at, len);
                    }
                }
            }
        };
        for ((z, x, y), want) in tiles {
            let (offset, length) = find(zxy_to_tile_id(z, x, y)).unwrap();
            assert!(offset >= data_offset);
            let mut f = std::fs::File::open(&path).unwrap();
            use std::io::{Seek, SeekFrom};
            f.seek(SeekFrom::Start(offset)).unwrap();
            let mut got = vec![0u8; length as usize];
            f.read_exact(&mut got).unwrap();
            assert_eq!(got, want);
        }
        // Inside the leaf's range, but not a tile it lists.
        assert_eq!(find(zxy_to_tile_id(13, 0, 0)), None);
        assert_eq!(leaves_read, 5);

        // Cut short: the last tile is past the end.
        let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        f.set_len(c.file_bytes - 1).unwrap();
        let e = check_archive(&path).unwrap_err().to_string();
        assert!(e.contains("past the end"), "{e}");
    }

    #[test]
    fn archive_is_read_by_its_directories_small() {
        archive_is_read_by_its_directories(4096);
    }

    /// Tile data past 4 GiB, in a sparse file (Unix file systems keep only the
    /// written bytes).
    #[cfg(unix)]
    #[test]
    fn archive_is_read_by_its_directories_past_4_gib() {
        archive_is_read_by_its_directories(5 << 30);
    }

    #[test]
    fn counts_must_match_the_header() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("basemap-x.pmtiles");
        write_archive(&path, &[((0, 0, 0), b"a"), ((1, 0, 0), b"b")], 1024);
        let mut b = std::fs::read(&path).unwrap();
        b[80..88].copy_from_slice(&3u64.to_le_bytes());
        std::fs::write(&path, &b).unwrap();
        let e = check_archive(&path).unwrap_err().to_string();
        assert!(e.contains("3 tile entries"), "{e}");
    }
}
