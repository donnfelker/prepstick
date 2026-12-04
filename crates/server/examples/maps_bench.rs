//! Map tile benchmark for a large region pack (bead ps-te1.2, North America).
//!
//! Starts the app server in a child process on a stick folder that holds only
//! `maps/`, then reads one basemap from it the way the browser's `pmtiles` library
//! does while MapLibre pans: the first 16 KiB for the header and root directory,
//! leaf directories by range with a cache of 100 (`pmtiles` 4.5.0), and each tile
//! by range, six requests at a time. The pans: the continent at zoom 0 to 4, a few
//! cities at zoom 13, and a long pan at zoom 13. Prints the server's start time,
//! request times, and the server's memory (Linux only: `/proc/<pid>/status`).
//!
//! ```text
//! cargo run --release -p prepstick-server --example maps_bench -- <stick folder> [basemap file]
//! ```

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context, bail, ensure};
use futures::StreamExt;
use prepstick_common::{EngineState, HostInfo, StickPaths, Tier};
use prepstick_maps::pmtiles::{self, Entry, Layout, Lookup};
use prepstick_server::{AppConfig, ServerOptions};
use serde_json::Value;
use tokio::io::AsyncBufReadExt;
use tokio::sync::{mpsc, watch};

const TOKEN_HEADER: &str = "X-Prepstick-Token"; // ubs:ignore[rust.security.hardcoded-secrets] HTTP header name, not a secret
/// Directories the browser library keeps (`maxCacheEntries` in `pmtiles` 4.5.0).
const DIR_CACHE: usize = 100;
/// What the browser library reads first: the header and the root directory.
const FIRST_READ: u64 = 16_384;
/// Requests in flight at once, as browsers allow per host over HTTP/1.1.
const PARALLEL: usize = 6;
/// Tiles in view on a 1920 by 1080 screen: 4 by 3 tiles of 512 pixels, plus the
/// partly visible column and row.
const VIEW: (i64, i64) = (5, 4);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("serve") => serve(Path::new(args.get(2).context("serve <stick folder>")?)).await,
        Some(stick) => {
            let file = args
                .get(2)
                .map(String::as_str)
                .unwrap_or("basemap-north-america.pmtiles");
            bench(Path::new(stick), file).await
        }
        None => bail!("usage: maps_bench <stick folder> [basemap file]"),
    }
}

/// The child: the app server on `stick`, with no model. Prints `ready <url>
/// <token>` once it answers, then runs until killed.
async fn serve(stick: &Path) -> anyhow::Result<()> {
    let data = tempfile::tempdir()?;
    let (engine_tx, engine) = watch::channel(EngineState::NoModel);
    let (control, control_rx) = mpsc::channel(8);
    let token = format!("bench-{}", std::process::id()); // ubs:ignore[rust.security.non-crypto-random] local bench id, not a production secret
    let config = AppConfig {
        paths: StickPaths::new(stick),
        data_dir: data.path().join("data"),
        profile_warning: None,
        stick: Default::default(),
        session_token: token.clone(),
        host: HostInfo::default(),
        host_tier: Tier::Standard,
        manifest: None,
        engine,
        embedding: None,
        control,
        speech: None,
        port: 0,
    };
    let server = prepstick_server::start_with(config, ServerOptions::default()).await?;
    println!("ready http://{} {token}", server.addr);
    let _keep = (server, engine_tx, control_rx, data);
    std::future::pending::<()>().await;
    Ok(())
}

async fn bench(stick: &Path, file: &str) -> anyhow::Result<()> {
    let started = Instant::now();
    let mut child = tokio::process::Command::new(std::env::current_exe()?)
        .arg("serve")
        .arg(stick)
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let pid = child.id().context("the server has no process id")?;
    let stdout = child.stdout.take().context("the server has no output")?;
    let line = tokio::io::BufReader::new(stdout)
        .lines()
        .next_line()
        .await?
        .context("the server stopped before it was ready")?;
    let ready = started.elapsed();
    let mut words = line.split_whitespace();
    ensure!(words.next() == Some("ready"), "unexpected line: {line}");
    let base = words.next().context("no url")?.to_string();
    let token = words.next().context("no token")?.to_string();
    let client = reqwest::Client::builder().no_proxy().build()?;

    let t = Instant::now();
    let packs: Value = client
        .get(format!("{base}/api/maps"))
        .header(TOKEN_HEADER, &token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let packs_time = t.elapsed();
    println!(
        "server ready {} ms after start; GET /api/maps {} ms; memory {}",
        ready.as_millis(),
        packs_time.as_millis(),
        memory_text(pid)
    );
    for r in packs["regions"].as_array().into_iter().flatten() {
        for l in r["layers"].as_array().into_iter().flatten() {
            println!(
                "  {} {}: {} bytes, zoom {} to {}",
                r["id"].as_str().unwrap_or("?"),
                l["file"].as_str().unwrap_or("?"),
                l["size_bytes"],
                l["min_zoom"],
                l["max_zoom"]
            );
        }
    }

    let has_places = packs["regions"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|r| !r["gazetteer"].is_null());
    if has_places {
        places(&client, &base, &token, pid).await?;
    }

    let mut reader = Reader::open(client.clone(), &base, &token, file).await?;
    println!(
        "first read ({FIRST_READ} bytes: header and root directory, {} entries) {} ms; memory {}",
        reader.root.len(),
        reader.first_read.as_millis(),
        memory_text(pid)
    );

    let continent = {
        let mut views: Vec<Vec<Tile>> = (0..4u8)
            .map(|z| {
                let (x, y) = tile_of(50.0, -100.0, z);
                view(z, x, y)
            })
            .collect();
        // Alaska, Hudson Bay, Newfoundland, the Caribbean, Panama, Baja California,
        // and back to Alaska.
        views.extend(pan(
            4,
            &[
                (64.0, -150.0),
                (60.0, -90.0),
                (50.0, -55.0),
                (20.0, -70.0),
                (9.0, -80.0),
                (28.0, -115.0),
                (64.0, -150.0),
            ],
        ));
        views
    };
    reader
        .run("continent, zoom 0 to 4", &continent, pid)
        .await?;

    let cities = [
        ("New York", 40.71, -74.01),
        ("Toronto", 43.65, -79.38),
        ("Mexico City", 19.43, -99.13),
        ("Los Angeles", 34.05, -118.24),
        ("Chicago", 41.88, -87.63),
        ("Anchorage", 61.22, -149.9),
    ];
    let mut city_views = Vec::new();
    for (_, lat, lon) in cities {
        let (x, y) = tile_of(lat, lon, 13);
        // 15 tiles east, then 8 north.
        city_views.extend((0..=15).map(|dx| view(13, x + dx, y)));
        city_views.extend((1..=8).map(|dy| view(13, x + 15, y - dy)));
    }
    reader
        .run(
            "six cities, zoom 13, 23 tiles of panning each",
            &city_views,
            pid,
        )
        .await?;

    let long = pan(13, &[(40.71, -74.01), (41.82, -71.41), (42.36, -71.06)]);
    reader
        .run("New York to Boston, zoom 13", &long, pid)
        .await?;

    println!("end: memory {}", memory_text(pid));
    child.kill().await?;
    Ok(())
}

/// Place search and "Ask about this spot", in the order a user might: the first
/// of each reads the gazetteer from disk.
async fn places(client: &reqwest::Client, base: &str, token: &str, pid: u32) -> anyhow::Result<()> {
    let queries = [
        "/api/maps/spot?lat=40.7128&lon=-74.006",
        "/api/maps/places?q=hospital&lat=40.7128&lon=-74.006",
        "/api/maps/places?q=Toronto",
        "/api/maps/places?q=creek&lat=39.74&lon=-104.99",
        "/api/maps/spot?lat=61.2181&lon=-149.9003",
        "/api/maps/spot?lat=19.4326&lon=-99.1332",
        "/api/maps/places?q=pharmacy&lat=19.4326&lon=-99.1332",
        "/api/maps/spot?lat=64.18&lon=-51.69",
        "/api/maps/spot?lat=30&lon=-140",
        "/api/maps/places?q=springfield",
        "/api/maps/spot?lat=40.7128&lon=-74.006",
    ];
    println!("place search and spot:");
    for q in queries {
        let t = Instant::now();
        let v: Value = client
            .get(format!("{base}{q}"))
            .header(TOKEN_HEADER, token)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let took = t.elapsed();
        let first = if q.contains("/spot") {
            let n = &v["nearest"];
            format!(
                "region {}, settlement {}, hospital {}",
                v["region"].as_str().unwrap_or("none"),
                n["settlement"]["name"].as_str().unwrap_or("none"),
                n["hospital"]["name"]
                    .as_str()
                    .map(|h| format!("{h} ({} km)", n["hospital"]["distance_km"]))
                    .unwrap_or("none".into())
            )
        } else {
            let a = v.as_array().map(Vec::as_slice).unwrap_or_default();
            a.first().map_or("no match".into(), |p| {
                format!(
                    "{} matches, first {} ({}){}",
                    a.len(),
                    p["name"].as_str().unwrap_or("?"),
                    p["kind"].as_str().unwrap_or("?"),
                    p.get("distance_km")
                        .map(|d| format!(", {d} km"))
                        .unwrap_or_default()
                )
            })
        };
        println!("  {q}: {:.1} ms; {first}", took.as_secs_f64() * 1000.0);
    }
    println!("  memory {}", memory_text(pid));
    Ok(())
}

type Tile = (u8, u32, u32);

/// The tile holding a point.
fn tile_of(lat: f64, lon: f64, z: u8) -> (i64, i64) {
    let n = (1u64 << z) as f64;
    let x = (lon + 180.0) / 360.0 * n;
    let r = lat.to_radians();
    let y = (1.0 - (r.tan() + 1.0 / r.cos()).ln() / std::f64::consts::PI) / 2.0 * n;
    (x.floor() as i64, y.floor() as i64)
}

/// The tiles in view around a center tile.
fn view(z: u8, cx: i64, cy: i64) -> Vec<Tile> {
    let n = 1i64 << z;
    let mut out = Vec::new();
    for dx in 0..VIEW.0 {
        for dy in 0..VIEW.1 {
            let x = (cx - VIEW.0 / 2 + dx).rem_euclid(n);
            let y = cy - VIEW.1 / 2 + dy;
            if (0..n).contains(&y) {
                out.push((z, x as u32, y as u32));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Views along a line through `points`, one tile per step.
fn pan(z: u8, points: &[(f64, f64)]) -> Vec<Vec<Tile>> {
    let mut views = Vec::new();
    for w in points.windows(2) {
        let (x0, y0) = tile_of(w[0].0, w[0].1, z);
        let (x1, y1) = tile_of(w[1].0, w[1].1, z);
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for s in 0..steps {
            views.push(view(
                z,
                x0 + (x1 - x0) * s / steps,
                y0 + (y1 - y0) * s / steps,
            ));
        }
    }
    if let Some(&(lat, lon)) = points.last() {
        let (x, y) = tile_of(lat, lon, z);
        views.push(view(z, x, y));
    }
    views
}

enum Walk {
    Tile(u64, u64),
    Empty,
    NeedLeaf(u64, u64),
}

/// What the browser library does for one archive.
struct Reader {
    client: reqwest::Client,
    url: String,
    token: String,
    layout: Layout,
    root: Vec<Entry>,
    first_read: Duration,
    /// Leaf directories by offset, with when each was last used.
    leaves: HashMap<u64, (Vec<Entry>, Cell<u64>)>,
    clock: Cell<u64>,
    /// Tiles already shown once (MapLibre keeps them).
    shown: HashSet<Tile>,
}

impl Reader {
    async fn open(
        client: reqwest::Client,
        base: &str,
        token: &str,
        file: &str,
    ) -> anyhow::Result<Self> {
        let mut r = Self {
            client,
            url: format!("{base}/maps/{file}"),
            token: token.to_string(),
            layout: Layout::default(),
            root: Vec::new(),
            first_read: Duration::ZERO,
            leaves: HashMap::new(),
            clock: Cell::new(0),
            shown: HashSet::new(),
        };
        let (head, took) = r.get(0, FIRST_READ).await?;
        r.first_read = took;
        r.layout = pmtiles::parse_layout(&head)?;
        let start = usize::try_from(r.layout.root_offset)?;
        let end = start + usize::try_from(r.layout.root_length)?;
        ensure!(
            end <= head.len(),
            "the root directory is past the first read"
        );
        r.root = pmtiles::decode_directory(&pmtiles::decompress(
            &head[start..end],
            r.layout.internal_compression,
        )?)?;
        Ok(r)
    }

    async fn get(&self, offset: u64, length: u64) -> anyhow::Result<(Vec<u8>, Duration)> {
        let t = Instant::now();
        let body = self
            .client
            .get(&self.url)
            .header(TOKEN_HEADER, &self.token)
            .header("Range", format!("bytes={}-{}", offset, offset + length - 1))
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        ensure!(body.len() as u64 == length, "short read at {offset}");
        Ok((body.to_vec(), t.elapsed()))
    }

    /// From the root down through the cached leaves, as far as they reach.
    fn walk(&self, id: u64) -> Walk {
        let mut dir: &[Entry] = &self.root;
        // The spec allows leaves under leaves; writers use one level.
        for _ in 0..4 {
            match pmtiles::lookup(&self.layout, dir, id) {
                Lookup::Tile(at, len) => return Walk::Tile(at, len),
                Lookup::Missing => return Walk::Empty,
                Lookup::Leaf(at, len) => match self.leaves.get(&at) {
                    Some((d, used)) => {
                        self.clock.set(self.clock.get() + 1);
                        used.set(self.clock.get());
                        dir = d.as_slice();
                    }
                    None => return Walk::NeedLeaf(at, len),
                },
            }
        }
        Walk::Empty
    }

    fn keep_leaf(&mut self, at: u64, entries: Vec<Entry>) {
        self.clock.set(self.clock.get() + 1);
        self.leaves
            .insert(at, (entries, Cell::new(self.clock.get())));
        // The root counts against the browser's cache too.
        while self.leaves.len() + 1 > DIR_CACHE {
            let Some(oldest) = self
                .leaves
                .iter()
                .min_by_key(|(_, (_, used))| used.get())
                .map(|(at, _)| *at)
            else {
                break;
            };
            self.leaves.remove(&oldest);
        }
    }

    async fn run(&mut self, name: &str, views: &[Vec<Tile>], pid: u32) -> anyhow::Result<()> {
        let before = memory(pid);
        let mut peak_rss = before.map_or(0, |m| m.0);
        let (mut tile_times, mut leaf_times, mut view_times) = (Vec::new(), Vec::new(), Vec::new());
        let (mut tile_bytes, mut leaf_bytes, mut empty) = (0u64, 0u64, 0u64);
        for v in views {
            let new: Vec<Tile> = v
                .iter()
                .filter(|t| !self.shown.contains(t))
                .copied()
                .collect();
            if new.is_empty() {
                continue;
            }
            let t = Instant::now();
            // Directories first (leaves under leaves need another round).
            let ranges = loop {
                let mut need = Vec::new();
                let mut ranges = Vec::new();
                let mut missing = 0;
                for &(z, x, y) in &new {
                    match self.walk(pmtiles::zxy_to_tile_id(z, x, y)) {
                        Walk::Tile(at, len) => ranges.push((at, len)),
                        Walk::Empty => missing += 1,
                        Walk::NeedLeaf(at, len) => need.push((at, len)),
                    }
                }
                if need.is_empty() {
                    empty += missing;
                    break ranges;
                }
                need.sort_unstable();
                need.dedup();
                let this = &*self;
                let got: Vec<_> = futures::stream::iter(need.iter().map(|&(at, len)| async move {
                    this.get(at, len).await.map(|(b, d)| (at, b, d))
                }))
                .buffer_unordered(PARALLEL)
                .collect()
                .await;
                for g in got {
                    let (at, b, d) = g?;
                    leaf_times.push(d);
                    leaf_bytes += b.len() as u64;
                    let entries = pmtiles::decode_directory(&pmtiles::decompress(
                        &b,
                        self.layout.internal_compression,
                    )?)?;
                    self.keep_leaf(at, entries);
                }
            };
            let this = &*self;
            let got: Vec<_> = futures::stream::iter(
                ranges
                    .iter()
                    .map(|&(at, len)| async move { this.get(at, len).await }),
            )
            .buffer_unordered(PARALLEL)
            .collect()
            .await;
            for g in got {
                let (b, d) = g?;
                tile_times.push(d);
                tile_bytes += b.len() as u64;
            }
            view_times.push(t.elapsed());
            self.shown.extend(new);
            if let Some(m) = memory(pid) {
                peak_rss = peak_rss.max(m.0);
            }
        }
        println!("{name}:");
        println!(
            "  {} views with new tiles, {} tiles ({} bytes), {} not in the archive",
            view_times.len(),
            tile_times.len(),
            tile_bytes,
            empty
        );
        println!("  tile request ms: {}", summary(&mut tile_times));
        println!(
            "  leaf directories read: {} ({} bytes), ms: {}; {} kept",
            leaf_times.len(),
            leaf_bytes,
            summary(&mut leaf_times),
            self.leaves.len()
        );
        println!(
            "  whole view (directories and tiles) ms: {}",
            summary(&mut view_times)
        );
        println!(
            "  server memory: before {}, highest seen while panning {} kB RSS, after {}",
            before.map_or("?".into(), |m| format!("{} kB RSS", m.0)),
            peak_rss,
            memory_text(pid)
        );
        Ok(())
    }
}

/// `p50 / p95 / max`.
fn summary(times: &mut [Duration]) -> String {
    if times.is_empty() {
        return "none".into();
    }
    times.sort_unstable();
    let at = |q: f64| times[((times.len() - 1) as f64 * q).round() as usize];
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    format!(
        "p50 {:.1}, p95 {:.1}, max {:.1}",
        ms(at(0.5)),
        ms(at(0.95)),
        ms(at(1.0))
    )
}

/// `(VmRSS, VmHWM)` in kB, on Linux.
fn memory(pid: u32) -> Option<(u64, u64)> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let get = |key: &str| -> Option<u64> {
        s.lines()
            .find(|l| l.starts_with(key))?
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()
    };
    Some((get("VmRSS:")?, get("VmHWM:")?))
}

fn memory_text(pid: u32) -> String {
    memory(pid).map_or("not measured on this system".into(), |(rss, hwm)| {
        format!("{rss} kB RSS (peak {hwm} kB)")
    })
}
