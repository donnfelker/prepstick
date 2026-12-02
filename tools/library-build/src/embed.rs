//! `library-build embed`: embed every passage of a built index for hybrid search.
//!
//! Starts llama-server with `--embedding` on 127.0.0.1 (random port, random API key),
//! or uses one that is already running (`--engine-url`), sends passages in batches
//! from a few threads, and writes the index file's vector file (`<pack>.vectors.bin`
//! beside `<pack>.sqlite`, or `vectors.bin` beside an older `library.sqlite`; see
//! `prepstick_library::vectors`). Progress goes to a `.partial` file as it runs, so an
//! interrupted run resumes where it stopped.
//!
//! `--reuse <old vectors.bin> --reuse-index <old library.sqlite>` copies the stored
//! vector of every passage whose embedded text (title and passage) is the same in the
//! old index, and embeds only the rest. The old file must use the same model,
//! prefixes, and quantization, and must belong to that old index.
//!
//! `--lead-only-pack <id>` embeds one passage per article of that pack: its lead
//! (see [`lead_index`]). The other passages of the pack are found by keyword search
//! only. The Full Wikipedia pack is built this way
//! (`docs/decisions/2026-11-14-wikipedia-full-lead-vectors.md`).

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::Args;
use prepstick_library::embed::{EmbedSpec, Embedder, HttpEmbedder, embed_fitting};
use prepstick_library::vectors::{self, Quant, VectorMeta};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};

#[derive(Debug, Args)]
pub struct EmbedArgs {
    /// Built index file (`library/index/<pack>.sqlite`).
    #[arg(long)]
    pub index: PathBuf,
    /// Embedding model (GGUF).
    #[arg(long)]
    pub model_file: PathBuf,
    /// Stable model id stored with the vectors, e.g. bge-small-en-v1.5-q8_0.
    #[arg(long)]
    pub model_id: String,
    /// Prefix the model card asks for on search queries.
    #[arg(long, default_value = "")]
    pub query_prefix: String,
    /// Prefix the model card asks for on documents.
    #[arg(long, default_value = "")]
    pub document_prefix: String,
    /// Tokens per input (the engine's per-slot context). Longer passages are cut.
    #[arg(long, default_value_t = 512)]
    pub max_tokens: usize,
    /// llama-server to start (with --embedding). Not needed with --engine-url.
    #[arg(long)]
    pub engine: Option<PathBuf>,
    /// Use an embedding engine that is already running on 127.0.0.1.
    #[arg(long)]
    pub engine_url: Option<String>,
    /// API key for --engine-url.
    #[arg(long)]
    pub api_key: Option<String>,
    /// Output file (default: `<pack>.vectors.bin` beside `<pack>.sqlite`).
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// int8 (shipped) or f32 (only to measure what int8 costs).
    #[arg(long, default_value = "int8")]
    pub quant: String,
    /// Only embed the passage ids in this file (one per line). For comparing models.
    #[arg(long)]
    pub pids_file: Option<PathBuf>,
    /// Passages per request.
    #[arg(long, default_value_t = 32)]
    pub batch: usize,
    /// Requests in flight (also the engine's slot count when this tool starts it).
    #[arg(long, default_value_t = 4)]
    pub concurrency: usize,
    /// Engine threads when this tool starts it (default: llama-server's choice).
    #[arg(long)]
    pub threads: Option<usize>,
    /// Run the engine on the CPU only.
    #[arg(long)]
    pub cpu: bool,
    /// Vector file of an earlier index: passages with the same text keep their vector.
    #[arg(long, requires = "reuse_index")]
    pub reuse: Option<PathBuf>,
    /// The index that `--reuse` was built for.
    #[arg(long, requires = "reuse")]
    pub reuse_index: Option<PathBuf>,
    /// Embed only each article's lead passage in this pack (repeatable).
    #[arg(long)]
    pub lead_only_pack: Vec<String>,
}

/// Passages of an article looked at when picking its lead.
const LEAD_WINDOW: usize = 3;

/// Share of a passage's characters on prose lines (see [`lead_index`]).
fn prose_share(text: &str) -> f64 {
    let total: usize = text.lines().map(|l| l.chars().count()).sum();
    if total == 0 {
        return 0.0;
    }
    let prose: usize = text
        .lines()
        .filter(|l| {
            let l = l.trim();
            l.chars().count() >= 100 && !l.contains(" | ")
        })
        .map(|l| l.chars().count())
        .sum();
    prose as f64 / total as f64
}

/// Which of an article's first passages is its lead: the first of the first
/// [`LEAD_WINDOW`] that is mostly prose (half its characters on lines of 100 or more
/// characters that are not `Field | value` infobox rows), else the first passage.
/// Wikipedia articles open with the infobox, so passage 0 is often only infobox rows.
pub fn lead_index(first: &[&str]) -> usize {
    first
        .iter()
        .take(LEAD_WINDOW)
        .position(|t| prose_share(t) >= 0.5)
        .unwrap_or(0)
}

/// Passage ids left out by `--lead-only-pack`: every passage of those packs except
/// each article's lead.
fn non_lead_pids(conn: &Connection, packs: &[String]) -> Result<HashSet<u32>> {
    let mut out = HashSet::new();
    if packs.is_empty() {
        return Ok(out);
    }
    let mut stmt = conn.prepare(
        "SELECT p.pid, p.article_id, p.text FROM passages p JOIN articles a ON a.id = p.article_id
         WHERE a.pack = ?1 ORDER BY p.article_id, p.idx",
    )?;
    for pack in packs {
        let mut rows = stmt.query([pack])?;
        let mut current: Option<String> = None;
        let mut group: Vec<(u32, String)> = Vec::new();
        let flush = |group: &mut Vec<(u32, String)>, out: &mut HashSet<u32>| {
            if group.is_empty() {
                return;
            }
            let texts: Vec<&str> = group.iter().map(|(_, t)| t.as_str()).collect();
            let lead = lead_index(&texts);
            for (i, (pid, _)) in group.iter().enumerate() {
                if i != lead {
                    out.insert(*pid);
                }
            }
            group.clear();
        };
        while let Some(r) = rows.next()? {
            let pid = u32::try_from(r.get::<_, i64>(0)?)?;
            let article: String = r.get(1)?;
            if current.as_deref() != Some(&article) {
                flush(&mut group, &mut out);
                current = Some(article);
            }
            // Only the first passages can be the lead; keep the rest as ids only.
            let text = if group.len() < LEAD_WINDOW {
                r.get(2)?
            } else {
                String::new()
            };
            group.push((pid, text));
        }
        flush(&mut group, &mut out);
    }
    Ok(out)
}

/// Key of the text a passage is embedded as.
fn text_key(spec: &EmbedSpec, title: &str, text: &str) -> [u8; 32] {
    Sha256::digest(spec.document_text(title, text).as_bytes()).into()
}

/// Copy vectors from `--reuse` for passages whose text did not change. Returns the
/// pids copied.
fn reuse_vectors(
    args: &EmbedArgs,
    spec: &EmbedSpec,
    quant: Quant,
    conn: &Connection,
    done: &HashSet<u32>,
    skip: &HashSet<u32>,
    writer: &mut vectors::PartialWriter,
) -> Result<HashSet<u32>> {
    let (Some(old_vec), Some(old_index)) = (&args.reuse, &args.reuse_index) else {
        return Ok(HashSet::new());
    };
    let old = vectors::VectorIndex::open(old_vec)?;
    let m = old.meta();
    if m.model != *spec || m.quant != quant {
        eprintln!(
            "{} was made with {} ({:?}), not {} ({:?}); embedding every passage instead",
            old_vec.display(),
            m.model.model_id,
            m.quant,
            spec.model_id,
            quant
        );
        return Ok(HashSet::new());
    }
    let oc = Connection::open_with_flags(old_index, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("opening {}", old_index.display()))?;
    let built: Option<String> = oc
        .query_row("SELECT value FROM meta WHERE key = 'built_at'", [], |r| {
            r.get(0)
        })
        .ok();
    let n: i64 = oc.query_row("SELECT COUNT(*) FROM passages", [], |r| r.get(0))?;
    if m.index_built_at != built || m.index_passages != Some(n.max(0) as u64) {
        eprintln!(
            "{} was not built for {}; embedding every passage instead",
            old_vec.display(),
            old_index.display()
        );
        return Ok(HashSet::new());
    }
    let mut by_text: std::collections::HashMap<[u8; 32], u32> =
        std::collections::HashMap::with_capacity(n.max(0) as usize);
    let mut stmt = oc.prepare(
        "SELECT p.pid, a.title, p.text FROM passages p JOIN articles a ON a.id = p.article_id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let pid: i64 = r.get(0)?;
        let title: String = r.get(1)?;
        let text: String = r.get(2)?;
        by_text.insert(text_key(spec, &title, &text), u32::try_from(pid)?);
    }
    let mut copied = HashSet::new();
    let mut stmt = conn.prepare(
        "SELECT p.pid, a.title, p.text FROM passages p JOIN articles a ON a.id = p.article_id",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let pid = u32::try_from(r.get::<_, i64>(0)?)?;
        if done.contains(&pid) || skip.contains(&pid) {
            continue;
        }
        let title: String = r.get(1)?;
        let text: String = r.get(2)?;
        if let Some(raw) = by_text
            .get(&text_key(spec, &title, &text))
            .and_then(|old_pid| old.raw_record(*old_pid))
        {
            writer.push_raw(pid, raw)?;
            copied.insert(pid);
        }
    }
    writer.flush()?;
    Ok(copied)
}

/// SHA-256 of a file, lowercase hex.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

struct Engine {
    child: Option<Child>,
    embedder: Arc<HttpEmbedder>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn start_engine(args: &EmbedArgs) -> Result<Engine> {
    let timeout = Duration::from_secs(300);
    if let Some(url) = &args.engine_url {
        return Ok(Engine {
            child: None,
            embedder: Arc::new(HttpEmbedder::from_base_url(
                url,
                args.api_key.clone(),
                timeout,
            )?),
        });
    }
    let Some(exe) = &args.engine else {
        bail!("pass --engine <llama-server> or --engine-url <http://127.0.0.1:port>");
    };
    let port = {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
        l.local_addr()?.port()
    };
    let key = hex::encode(Sha256::digest(format!(
        "{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    )));
    let slots = args.concurrency.max(1) * args.batch.max(1);
    let mut cmd = Command::new(exe);
    cmd.args(["--host", "127.0.0.1", "--port", &port.to_string()])
        .arg("--model")
        .arg(&args.model_file)
        .args(["--embedding", "--offline", "--no-ui", "--log-colors", "off"])
        .args(["--parallel", &slots.to_string()])
        .args(["--ctx-size", &(slots * args.max_tokens).to_string()])
        .args([
            "--batch-size",
            &(slots * args.max_tokens).min(16384).to_string(),
        ])
        .args(["--ubatch-size", &args.max_tokens.max(512).to_string()])
        .env("LLAMA_API_KEY", &key)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(t) = args.threads {
        cmd.args([
            "--threads",
            &t.to_string(),
            "--threads-batch",
            &t.to_string(),
        ]);
    }
    if args.cpu {
        cmd.args(["--device", "none"]);
    }
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    let child = cmd
        .spawn()
        .with_context(|| format!("starting {}", exe.display()))?;
    let engine = Engine {
        child: Some(child),
        embedder: Arc::new(HttpEmbedder::new(port, Some(key), timeout)),
    };
    let started = Instant::now();
    loop {
        if engine.embedder.embed(&["ready?".to_string()]).is_ok() {
            break;
        }
        if started.elapsed() > Duration::from_secs(120) {
            bail!("the embedding engine did not start within 120 s");
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    eprintln!("embedding engine ready on 127.0.0.1:{port}");
    Ok(engine)
}

pub fn embed(args: EmbedArgs) -> Result<()> {
    let quant = match args.quant.as_str() {
        "int8" => Quant::Int8,
        "f32" => Quant::F32,
        q => bail!("--quant must be int8 or f32, got {q}"),
    };
    let out = args
        .out
        .clone()
        .unwrap_or_else(|| prepstick_library::bundled::vectors_file_for(&args.index));
    let partial = out.with_extension("bin.partial");
    eprintln!("hashing {}", args.model_file.display());
    let sha = sha256_file(&args.model_file)?;

    let conn = Connection::open_with_flags(&args.index, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("opening {}", args.index.display()))?;
    let built_at: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key = 'built_at'", [], |r| {
            r.get(0)
        })
        .ok();
    let index_passages: i64 = conn.query_row("SELECT COUNT(*) FROM passages", [], |r| r.get(0))?;
    let stored: Option<i64> = conn
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'passage_count'",
            [],
            |r| r.get(0),
        )
        .ok();
    if stored.is_some_and(|n| n != index_passages) {
        bail!(
            "{} says it has {stored:?} passages but holds {index_passages}",
            args.index.display()
        );
    }

    let engine = start_engine(&args)?;
    let dims = engine.embedder.embed(&["dimension probe".to_string()])?[0].len();
    let spec = EmbedSpec {
        model_id: args.model_id.clone(),
        model_sha256: sha,
        dims,
        query_prefix: args.query_prefix.clone(),
        document_prefix: args.document_prefix.clone(),
        max_tokens: args.max_tokens,
    };
    let meta = VectorMeta {
        format: vectors::FORMAT,
        model: spec.clone(),
        quant,
        count: 0,
        index_built_at: built_at,
        index_passages: Some(index_passages.max(0) as u64),
        created_at: chrono::Utc::now().to_rfc3339(),
        build_seconds: None,
    };
    let (mut writer, mut done) = vectors::open_partial(&partial, &meta)?;
    let skip = non_lead_pids(&conn, &args.lead_only_pack)?;
    if !args.lead_only_pack.is_empty() {
        eprintln!(
            "lead passages only for {}: {} passages left to keyword search",
            args.lead_only_pack.join(", "),
            skip.len()
        );
    }
    let copied = reuse_vectors(&args, &spec, quant, &conn, &done, &skip, &mut writer)?;
    if args.reuse.is_some() {
        eprintln!(
            "reused {} vectors from {}",
            copied.len(),
            args.reuse.as_deref().unwrap_or(Path::new("")).display()
        );
    }
    done.extend(copied);
    let only: Option<HashSet<u32>> = match &args.pids_file {
        Some(p) => Some(
            std::fs::read_to_string(p)?
                .lines()
                .filter_map(|l| l.trim().parse().ok())
                .collect(),
        ),
        None => None,
    };
    let todo_total = only.as_ref().map_or(
        (index_passages.max(0) as usize).saturating_sub(skip.len()),
        HashSet::len,
    );
    eprintln!(
        "{} dims; {} of {todo_total} passages already done",
        dims,
        done.len()
    );

    let started = Instant::now();
    let (work_tx, work_rx) = mpsc::sync_channel::<Vec<(u32, String)>>(args.concurrency * 2);
    let work_rx = Arc::new(Mutex::new(work_rx));
    let (res_tx, res_rx) = mpsc::channel::<Result<Vec<(u32, Vec<f32>)>>>();
    let mut workers = Vec::new();
    for _ in 0..args.concurrency.max(1) {
        let rx = Arc::clone(&work_rx);
        let tx = res_tx.clone();
        let e = Arc::clone(&engine.embedder);
        workers.push(std::thread::spawn(move || {
            loop {
                let batch = match rx.lock().map(|r| r.recv()) {
                    Ok(Ok(b)) => b,
                    _ => return,
                };
                let texts: Vec<String> = batch.iter().map(|(_, t)| t.clone()).collect();
                let r = embed_fitting(e.as_ref(), &texts)
                    .map(|vs| batch.iter().map(|(p, _)| *p).zip(vs).collect::<Vec<_>>());
                if tx.send(r).is_err() {
                    return;
                }
            }
        }));
    }
    drop(res_tx);
    // Only workers hold the receiver now: if they all stop (after an error), sends fail
    // instead of blocking forever.
    drop(work_rx);

    let writer_thread = std::thread::spawn(move || -> Result<usize> {
        let mut writer = writer;
        let mut n = 0usize;
        let mut last = Instant::now();
        for r in res_rx {
            for (pid, v) in r? {
                writer.push(pid, &v)?;
                n += 1;
            }
            if last.elapsed() > Duration::from_secs(30) {
                writer.flush()?;
                last = Instant::now();
                let rate = n as f64 / started.elapsed().as_secs_f64().max(0.001);
                eprintln!("{n} embedded, {rate:.0} passages/s");
            }
        }
        writer.flush()?;
        Ok(n)
    });

    let mut stmt = conn.prepare(
        "SELECT p.pid, a.title, p.text FROM passages p JOIN articles a ON a.id = p.article_id
         ORDER BY p.pid",
    )?;
    let mut rows = stmt.query([])?;
    let mut batch = Vec::with_capacity(args.batch);
    let mut sent_ok = true;
    while let Some(r) = rows.next()? {
        let pid: i64 = r.get(0)?;
        let pid = u32::try_from(pid).context("passage id does not fit in 32 bits")?;
        if done.contains(&pid)
            || skip.contains(&pid)
            || only.as_ref().is_some_and(|o| !o.contains(&pid))
        {
            continue;
        }
        let title: String = r.get(1)?;
        let text: String = r.get(2)?;
        batch.push((pid, spec.document_text(&title, &text)));
        if batch.len() >= args.batch {
            if work_tx.send(std::mem::take(&mut batch)).is_err() {
                sent_ok = false;
                break;
            }
            batch.reserve(args.batch);
        }
    }
    if sent_ok && !batch.is_empty() {
        let _ = work_tx.send(batch);
    }
    drop(work_tx);
    for w in workers {
        let _ = w.join();
    }
    let new = writer_thread
        .join()
        .map_err(|_| anyhow::anyhow!("the writer thread stopped"))??;
    let secs = started.elapsed().as_secs_f64();
    eprintln!("embedded {new} passages in {secs:.0} s");

    let mut meta = meta;
    meta.build_seconds = Some(secs);
    let fin = vectors::finish(&partial, &out, meta)?;
    std::fs::remove_file(&partial)?;
    let size = std::fs::metadata(&out)?.len();
    println!(
        "{}: {} vectors, {} dims, {:?}, {} bytes, model {} sha256 {}",
        out.display(),
        fin.count,
        fin.model.dims,
        fin.quant,
        size,
        fin.model.model_id,
        fin.model.model_sha256
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lead_skips_an_infobox_passage() {
        let infobox = "Neustrelitz\nTown\nCountry | Germany\nState | Mecklenburg-Vorpommern\nPopulation | 20,191";
        let prose = "Neustrelitz is a town in the Mecklenburgische Seenplatte district in the state of Mecklenburg-Vorpommern, Germany. It is on the shore of the Zierker See.";
        assert_eq!(lead_index(&[infobox, prose, prose]), 1);
        assert_eq!(lead_index(&[prose, infobox]), 0);
        // No prose in the first passages: the first one.
        assert_eq!(lead_index(&[infobox, infobox, infobox, prose]), 0);
        assert_eq!(lead_index(&[]), 0);
    }

    #[test]
    fn non_lead_pids_keeps_one_passage_per_article() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE articles (id TEXT PRIMARY KEY, pack TEXT);
             CREATE TABLE passages (pid INTEGER PRIMARY KEY, article_id TEXT, idx INTEGER, text TEXT);
             INSERT INTO articles VALUES ('a', 'full'), ('b', 'full'), ('c', 'essentials');",
        )
        .unwrap();
        let long = "x ".repeat(80);
        let rows = [
            (1, "a", 0, "Country | X".to_string()),
            (2, "a", 1, long.clone()),
            (3, "a", 2, long.clone()),
            (4, "b", 0, long.clone()),
            (5, "c", 0, long.clone()),
            (6, "c", 1, long.clone()),
        ];
        for (pid, a, idx, t) in rows {
            conn.execute(
                "INSERT INTO passages VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![pid, a, idx, t],
            )
            .unwrap();
        }
        let skip = non_lead_pids(&conn, &["full".to_string()]).unwrap();
        assert_eq!(skip, HashSet::from([1, 3]));
        assert!(non_lead_pids(&conn, &[]).unwrap().is_empty());
    }
}
