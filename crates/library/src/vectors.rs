//! Passage vectors for the bundled library: a compact file beside the index.
//!
//! `library/index/vectors.bin`, little-endian:
//!
//! ```text
//! 8 bytes   magic "PSVEC\0\x01\0"
//! 4 bytes   header length H (u32)
//! H bytes   JSON header (VectorMeta): model id, SHA-256, dims, prefixes, quantization,
//!           record count, and the library index it was built from
//! padding   zero bytes up to a multiple of 16
//! records   one per passage, sorted by passage rowid (pid):
//!           pid u32 | scale f32 | dims values (i8 for "int8", f32 for "f32")
//! ```
//!
//! Vectors are unit length before quantization. An int8 value `q` stands for
//! `q * scale`, with `scale = max |v| / 127` per vector. Search is a brute-force dot
//! product over the memory-mapped records (integer math for int8, split across a few
//! threads), which is exact for the stored values and needs no index structure.
//!
//! The builder writes records to a `.partial` file as it goes (same record layout,
//! with its own small header), so a long build can stop and resume; [`finish`] sorts
//! them and writes the final file through a temporary file and a rename.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::embed::EmbedSpec;

pub const MAGIC: &[u8; 8] = b"PSVEC\0\x01\0";
const PARTIAL_MAGIC: &[u8; 8] = b"PSVECPRT";
pub const FORMAT: u32 = 1;
/// File name beside `library.sqlite`.
pub const FILE_NAME: &str = "vectors.bin";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quant {
    Int8,
    /// Full precision, for measuring what int8 costs. Not shipped.
    F32,
}

impl Quant {
    fn elem_bytes(self) -> usize {
        match self {
            Quant::Int8 => 1,
            Quant::F32 => 4,
        }
    }
    pub fn record_bytes(self, dims: usize) -> usize {
        8 + dims * self.elem_bytes()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorMeta {
    pub format: u32,
    pub model: EmbedSpec,
    pub quant: Quant,
    pub count: u64,
    /// `meta.built_at` of the library index the pids belong to.
    pub index_built_at: Option<String>,
    /// Passage count of that index.
    pub index_passages: Option<u64>,
    pub created_at: String,
    /// Wall time spent embedding, when known.
    #[serde(default)]
    pub build_seconds: Option<f64>,
}

/// `v` (unit length) as int8 values and their scale.
pub fn quantize(v: &[f32]) -> (f32, Vec<i8>) {
    let max = v.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    if max == 0.0 {
        return (0.0, vec![0; v.len()]);
    }
    let scale = max / 127.0;
    let q = v
        .iter()
        .map(|x| (x / scale).round().clamp(-127.0, 127.0) as i8)
        .collect();
    (scale, q)
}

fn encode_record(out: &mut Vec<u8>, pid: u32, v: &[f32], quant: Quant) {
    out.extend_from_slice(&pid.to_le_bytes());
    match quant {
        Quant::Int8 => {
            let (scale, q) = quantize(v);
            out.extend_from_slice(&scale.to_le_bytes());
            out.extend(q.iter().map(|&x| x as u8));
        }
        Quant::F32 => {
            out.extend_from_slice(&1.0_f32.to_le_bytes());
            for x in v {
                out.extend_from_slice(&x.to_le_bytes());
            }
        }
    }
}

/// A memory-mapped vector file.
pub struct VectorIndex {
    map: memmap2::Mmap,
    meta: VectorMeta,
    start: usize,
    record: usize,
    path: PathBuf,
}

/// Search threads. Brute force is memory-bound; a few threads are enough and leave
/// cores for the chat engine.
const SEARCH_THREADS: usize = 4;

impl VectorIndex {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        // SAFETY: the vector file is read-only stick data that does not change while the
        // app runs (like the library index, opened `immutable=1`). Every read below is
        // bounds-checked against the map's length.
        let map = unsafe { memmap2::Mmap::map(&file) }
            .with_context(|| format!("mapping {}", path.display()))?;
        let (meta, start) = read_header(&map, MAGIC)
            .with_context(|| format!("reading the header of {}", path.display()))?;
        if meta.format != FORMAT {
            bail!(
                "{} has format {}, this app reads {FORMAT}",
                path.display(),
                meta.format
            );
        }
        let record = meta.quant.record_bytes(meta.model.dims);
        let need = start as u64 + meta.count * record as u64;
        if (map.len() as u64) < need {
            bail!(
                "{} is truncated ({} bytes, header says {need})",
                path.display(),
                map.len()
            );
        }
        #[cfg(unix)]
        let _ = map.advise(memmap2::Advice::WillNeed);
        Ok(Self {
            map,
            meta,
            start,
            record,
            path: path.to_path_buf(),
        })
    }

    pub fn meta(&self) -> &VectorMeta {
        &self.meta
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn len(&self) -> usize {
        self.meta.count as usize
    }

    pub fn is_empty(&self) -> bool {
        self.meta.count == 0
    }

    /// Bytes of vector data (the part a search reads).
    pub fn data_bytes(&self) -> usize {
        self.len() * self.record
    }

    fn rec(&self, i: usize) -> &[u8] {
        let at = self.start + i * self.record;
        &self.map[at..at + self.record]
    }

    /// The stored record of passage `pid` without its pid (scale and values), for
    /// copying into another vector file with [`PartialWriter::push_raw`]. Records are
    /// sorted by pid, so this is a binary search.
    pub fn raw_record(&self, pid: u32) -> Option<&[u8]> {
        let (mut lo, mut hi) = (0usize, self.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            let r = self.rec(mid);
            let p = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
            match p.cmp(&pid) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(&r[4..]),
            }
        }
        None
    }

    /// The `k` passages most similar to `query` (unit length, `dims` values), best
    /// first, as (pid, cosine similarity).
    pub fn search(&self, query: &[f32], k: usize) -> Vec<(i64, f32)> {
        let n = self.len();
        if k == 0 || n == 0 || query.len() != self.meta.model.dims {
            return Vec::new();
        }
        let threads = SEARCH_THREADS.min(n.div_ceil(4096)).max(1);
        let per = n.div_ceil(threads);
        let quant = self.meta.quant;
        let (qscale, q8) = quantize(query);
        let mut parts: Vec<Vec<(f32, u32)>> = Vec::new();
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..threads)
                .map(|t| {
                    let (q8, query) = (&q8, query);
                    s.spawn(move || {
                        let lo = t * per;
                        let hi = ((t + 1) * per).min(n);
                        let mut top = TopK::new(k);
                        for i in lo..hi {
                            let r = self.rec(i);
                            let pid = u32::from_le_bytes([r[0], r[1], r[2], r[3]]);
                            let scale = f32::from_le_bytes([r[4], r[5], r[6], r[7]]);
                            let score = match quant {
                                Quant::Int8 => dot_i8(q8, &r[8..]) as f32 * scale * qscale,
                                Quant::F32 => dot_f32(query, &r[8..]),
                            };
                            top.push(score, pid);
                        }
                        top.into_sorted()
                    })
                })
                .collect();
            for h in handles {
                parts.push(h.join().unwrap_or_default());
            }
        });
        let mut top = TopK::new(k);
        for (score, pid) in parts.into_iter().flatten() {
            top.push(score, pid);
        }
        top.into_sorted()
            .into_iter()
            .map(|(s, p)| (p as i64, s))
            .collect()
    }
}

/// Integer dot product of a query and a stored int8 vector (bytes reinterpreted).
/// Written as a plain fold over fixed-size chunks so the compiler vectorizes it.
#[inline]
fn dot_i8(q: &[i8], x: &[u8]) -> i32 {
    let mut acc = [0i32; 16];
    let (qc, qr) = q.as_chunks::<16>();
    let (xc, xr) = x.as_chunks::<16>();
    for (a, b) in qc.iter().zip(xc) {
        for j in 0..16 {
            acc[j] += a[j] as i32 * (b[j] as i8) as i32;
        }
    }
    let mut sum: i32 = acc.iter().sum();
    for (a, b) in qr.iter().zip(xr) {
        sum += *a as i32 * (*b as i8) as i32;
    }
    sum
}

#[inline]
fn dot_f32(q: &[f32], x: &[u8]) -> f32 {
    q.iter()
        .zip(x.as_chunks::<4>().0)
        .map(|(a, b)| a * f32::from_le_bytes(*b))
        .sum()
}

/// Best `k` (score, pid) pairs seen so far.
pub(crate) struct TopK {
    k: usize,
    heap: BinaryHeap<Reverse<(Score, u32)>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Score(f32);
impl Eq for Score {}
impl PartialOrd for Score {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Score {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}

impl TopK {
    pub(crate) fn new(k: usize) -> Self {
        Self {
            k,
            heap: BinaryHeap::with_capacity(k + 1),
        }
    }

    #[inline]
    pub(crate) fn push(&mut self, score: f32, pid: u32) {
        if self.heap.len() < self.k {
            self.heap.push(Reverse((Score(score), pid)));
        } else if let Some(Reverse((min, _))) = self.heap.peek()
            && score > min.0
        {
            self.heap.pop();
            self.heap.push(Reverse((Score(score), pid)));
        }
    }

    /// Best first; ties by lower pid.
    pub(crate) fn into_sorted(self) -> Vec<(f32, u32)> {
        let mut v: Vec<(f32, u32)> = self
            .heap
            .into_iter()
            .map(|Reverse((s, p))| (s.0, p))
            .collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        v
    }
}

fn read_header(bytes: &[u8], magic: &[u8; 8]) -> Result<(VectorMeta, usize)> {
    if bytes.len() < 12 || &bytes[..8] != magic {
        bail!("not a Prep Stick vector file");
    }
    let hl = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let end = 12 + hl;
    if bytes.len() < end {
        bail!("header is truncated");
    }
    let meta: VectorMeta = serde_json::from_slice(&bytes[12..end]).context("bad header")?;
    Ok((meta, end.div_ceil(16) * 16))
}

fn header_bytes(meta: &VectorMeta, magic: &[u8; 8]) -> Result<Vec<u8>> {
    let json = serde_json::to_vec(meta)?;
    let mut out = Vec::with_capacity(json.len() + 32);
    out.extend_from_slice(magic);
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    while out.len() % 16 != 0 {
        out.push(0);
    }
    Ok(out)
}

/// Appends records to a `.partial` file. Reopening an existing partial file with the
/// same model and quantization resumes it.
pub struct PartialWriter {
    out: BufWriter<File>,
    quant: Quant,
    dims: usize,
    buf: Vec<u8>,
}

/// Open (or resume) `path` for `meta`. Returns the writer and the pids already done.
/// A record cut short by a crash is dropped.
pub fn open_partial(
    path: &Path,
    meta: &VectorMeta,
) -> Result<(PartialWriter, std::collections::HashSet<u32>)> {
    let mut done = std::collections::HashSet::new();
    let record = meta.quant.record_bytes(meta.model.dims);
    let file = if path.is_file() {
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .with_context(|| format!("opening {}", path.display()))?;
        let mut head = vec![0u8; 64 * 1024];
        let n = f.read(&mut head)?;
        let (old, start) = read_header(&head[..n], PARTIAL_MAGIC)
            .with_context(|| format!("reading {}", path.display()))?;
        if old.model != meta.model
            || old.quant != meta.quant
            || old.index_built_at != meta.index_built_at
        {
            bail!(
                "{} was started for another model or index; delete it to start over",
                path.display()
            );
        }
        let len = f.metadata()?.len() as usize;
        let whole = (len.saturating_sub(start)) / record;
        f.seek(SeekFrom::Start(start as u64))?;
        let mut r = std::io::BufReader::new(&mut f);
        let mut rec = vec![0u8; record];
        for _ in 0..whole {
            r.read_exact(&mut rec)?;
            done.insert(u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]));
        }
        drop(r);
        f.set_len((start + whole * record) as u64)?;
        f.seek(SeekFrom::End(0))?;
        f
    } else {
        let mut f = File::create(path).with_context(|| format!("creating {}", path.display()))?;
        f.write_all(&header_bytes(meta, PARTIAL_MAGIC)?)?;
        f
    };
    Ok((
        PartialWriter {
            out: BufWriter::with_capacity(1 << 20, file),
            quant: meta.quant,
            dims: meta.model.dims,
            buf: Vec::with_capacity(record),
        },
        done,
    ))
}

impl PartialWriter {
    pub fn push(&mut self, pid: u32, v: &[f32]) -> Result<()> {
        if v.len() != self.dims {
            bail!("vector has {} values, expected {}", v.len(), self.dims);
        }
        self.buf.clear();
        encode_record(&mut self.buf, pid, v, self.quant);
        self.out.write_all(&self.buf)?;
        Ok(())
    }

    /// Append a record copied from another file of the same model and quantization
    /// ([`VectorIndex::raw_record`]) under a new pid.
    pub fn push_raw(&mut self, pid: u32, raw: &[u8]) -> Result<()> {
        if raw.len() + 4 != self.quant.record_bytes(self.dims) {
            bail!(
                "copied record has {} bytes, expected {}",
                raw.len() + 4,
                self.quant.record_bytes(self.dims)
            );
        }
        self.out.write_all(&pid.to_le_bytes())?;
        self.out.write_all(raw)?;
        Ok(())
    }

    pub fn flush(&mut self) -> Result<()> {
        self.out.flush()?;
        self.out.get_ref().sync_data()?;
        Ok(())
    }
}

/// Turn a partial file into the final vector file at `out` (sorted by pid, one record
/// per pid). `meta.count` is set from the records. The partial file is kept; the
/// caller removes it.
pub fn finish(partial: &Path, out: &Path, mut meta: VectorMeta) -> Result<VectorMeta> {
    let bytes = std::fs::read(partial).with_context(|| format!("reading {}", partial.display()))?;
    let (pmeta, start) = read_header(&bytes, PARTIAL_MAGIC)?;
    if pmeta.model != meta.model || pmeta.quant != meta.quant {
        bail!("{} does not match this model", partial.display());
    }
    let record = meta.quant.record_bytes(meta.model.dims);
    let body = &bytes[start..];
    let mut recs: Vec<&[u8]> = body.chunks_exact(record).collect();
    recs.sort_by_key(|r| u32::from_le_bytes([r[0], r[1], r[2], r[3]]));
    recs.dedup_by_key(|r| u32::from_le_bytes([r[0], r[1], r[2], r[3]]));
    meta.count = recs.len() as u64;
    let tmp = out.with_extension("bin.tmp");
    {
        let mut w = BufWriter::with_capacity(1 << 20, File::create(&tmp)?);
        w.write_all(&header_bytes(&meta, MAGIC)?)?;
        for r in &recs {
            w.write_all(r)?;
        }
        w.flush()?;
        w.get_ref().sync_all()?;
    }
    std::fs::rename(&tmp, out)?;
    Ok(meta)
}

/// Write a vector file directly (tests and small sets).
pub fn write(out: &Path, meta: &VectorMeta, records: &[(u32, Vec<f32>)]) -> Result<()> {
    let partial = out.with_extension("bin.partial");
    let _ = std::fs::remove_file(&partial);
    let (mut w, _) = open_partial(&partial, meta)?;
    for (pid, v) in records {
        w.push(*pid, v)?;
    }
    w.flush()?;
    drop(w);
    finish(&partial, out, meta.clone())?;
    std::fs::remove_file(&partial)?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::embed::normalize;

    pub(crate) fn spec(dims: usize) -> EmbedSpec {
        EmbedSpec {
            model_id: "test-model".into(),
            model_sha256: "ab".repeat(32),
            dims,
            query_prefix: "q: ".into(),
            document_prefix: "d: ".into(),
            max_tokens: 512,
        }
    }

    pub(crate) fn meta(dims: usize, quant: Quant) -> VectorMeta {
        VectorMeta {
            format: FORMAT,
            model: spec(dims),
            quant,
            count: 0,
            index_built_at: Some("2026-11-06T00:00:00Z".into()),
            index_passages: Some(3),
            created_at: "2026-11-06T00:00:00Z".into(),
            build_seconds: None,
        }
    }

    fn unit(v: &[f32]) -> Vec<f32> {
        let mut v = v.to_vec();
        normalize(&mut v);
        v
    }

    #[test]
    fn quantize_round_trips_within_a_step() {
        let v = unit(&[0.3, -0.9, 0.1, 0.0]);
        let (scale, q) = quantize(&v);
        assert_eq!(q[1], -127);
        for (x, qi) in v.iter().zip(&q) {
            assert!((x - *qi as f32 * scale).abs() <= scale / 2.0 + 1e-6);
        }
        assert_eq!(quantize(&[0.0, 0.0]), (0.0, vec![0, 0]));
    }

    #[test]
    fn records_copy_under_new_pids() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.bin");
        let recs = vec![
            (3, unit(&[1.0, 0.0, 0.0])),
            (9, unit(&[0.0, 1.0, 0.0])),
            (4, unit(&[0.6, 0.8, 0.0])),
        ];
        write(&old, &meta(3, Quant::Int8), &recs).unwrap();
        let old = VectorIndex::open(&old).unwrap();
        assert!(old.raw_record(5).is_none());
        let partial = dir.path().join("new.bin.partial");
        let (mut w, _) = open_partial(&partial, &meta(3, Quant::Int8)).unwrap();
        w.push_raw(1, old.raw_record(9).unwrap()).unwrap();
        w.push_raw(2, old.raw_record(4).unwrap()).unwrap();
        assert!(w.push_raw(3, &[0u8; 2]).is_err());
        w.flush().unwrap();
        drop(w);
        let out = dir.path().join("new.bin");
        finish(&partial, &out, meta(3, Quant::Int8)).unwrap();
        let new = VectorIndex::open(&out).unwrap();
        assert_eq!(new.raw_record(1), old.raw_record(9));
        assert_eq!(new.raw_record(2), old.raw_record(4));
        assert_eq!(new.search(&unit(&[0.0, 1.0, 0.0]), 1)[0].0, 1);
    }

    #[test]
    fn dot_matches_naive_for_any_length() {
        for len in [1, 15, 16, 17, 384, 385] {
            let q: Vec<i8> = (0..len).map(|i| ((i * 37) % 255) as i8).collect();
            let x: Vec<u8> = (0..len).map(|i| ((i * 91 + 7) % 256) as u8).collect();
            let naive: i32 = q
                .iter()
                .zip(&x)
                .map(|(a, b)| *a as i32 * (*b as i8) as i32)
                .sum();
            assert_eq!(dot_i8(&q, &x), naive, "len {len}");
        }
    }

    #[test]
    fn write_open_search_int8_and_f32() {
        let dir = tempfile::tempdir().unwrap();
        for quant in [Quant::Int8, Quant::F32] {
            let path = dir.path().join(format!("v-{quant:?}.bin"));
            // Written out of order and with a duplicate: the file is sorted, one per pid.
            let recs = vec![
                (7, unit(&[0.0, 1.0, 0.0])),
                (2, unit(&[1.0, 0.0, 0.0])),
                (5, unit(&[0.7, 0.7, 0.0])),
                (2, unit(&[1.0, 0.1, 0.0])),
            ];
            write(&path, &meta(3, quant), &recs).unwrap();
            let idx = VectorIndex::open(&path).unwrap();
            assert_eq!(idx.len(), 3);
            assert_eq!(idx.meta().model.model_id, "test-model");
            let hits = idx.search(&unit(&[1.0, 0.0, 0.0]), 2);
            assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), vec![2, 5]);
            assert!(hits[0].1 > 0.98 && hits[0].1 <= 1.01, "{hits:?}");
            assert!((hits[1].1 - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.02);
            // Wrong dims or k = 0: nothing.
            assert!(idx.search(&[1.0, 0.0], 2).is_empty());
            assert!(idx.search(&unit(&[1.0, 0.0, 0.0]), 0).is_empty());
            // More than there is: everything, best first.
            assert_eq!(idx.search(&unit(&[0.0, 1.0, 0.0]), 10)[0].0, 7);
        }
    }

    #[test]
    fn search_splits_across_threads_like_one_pass() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.bin");
        let n = 20_000u32;
        let recs: Vec<(u32, Vec<f32>)> = (0..n)
            .map(|i| {
                let a = i as f32 * 0.001;
                (i, unit(&[a.sin(), a.cos(), (a * 3.0).sin()]))
            })
            .collect();
        write(&path, &meta(3, Quant::F32), &recs).unwrap();
        let idx = VectorIndex::open(&path).unwrap();
        let q = unit(&[0.2, 0.9, -0.1]);
        let hits = idx.search(&q, 25);
        let mut naive: Vec<(f32, u32)> = recs
            .iter()
            .map(|(p, v)| (v.iter().zip(&q).map(|(a, b)| a * b).sum(), *p))
            .collect();
        naive.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let want: Vec<i64> = naive[..25].iter().map(|x| x.1 as i64).collect();
        assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), want);
    }

    #[test]
    fn partial_files_resume_and_refuse_other_models() {
        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("v.bin.partial");
        let m = meta(3, Quant::Int8);
        {
            let (mut w, done) = open_partial(&partial, &m).unwrap();
            assert!(done.is_empty());
            w.push(1, &unit(&[1.0, 0.0, 0.0])).unwrap();
            w.push(2, &unit(&[0.0, 1.0, 0.0])).unwrap();
            w.flush().unwrap();
        }
        // A crash mid-record leaves a short tail; it is dropped on resume.
        {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&partial)
                .unwrap();
            f.write_all(&[9, 0, 0]).unwrap();
        }
        let (mut w, done) = open_partial(&partial, &m).unwrap();
        assert_eq!(done, [1, 2].into_iter().collect());
        w.push(3, &unit(&[0.0, 0.0, 1.0])).unwrap();
        assert!(w.push(4, &[1.0]).is_err());
        w.flush().unwrap();
        drop(w);
        let out = dir.path().join("v.bin");
        let fin = finish(&partial, &out, m.clone()).unwrap();
        assert_eq!(fin.count, 3);
        assert_eq!(VectorIndex::open(&out).unwrap().len(), 3);

        let mut other = m.clone();
        other.model.model_id = "other".into();
        assert!(open_partial(&partial, &other).is_err());
        // Not a vector file at all.
        std::fs::write(dir.path().join("junk.bin"), b"hello world, not vectors").unwrap();
        assert!(VectorIndex::open(&dir.path().join("junk.bin")).is_err());
    }
}
