//! `library-build`: fetches upstream sources into pack folders and builds the
//! bundled library from them.
//!
//! ```text
//! library-build fetch ready-gov --out tools/library-build/out/packs/essentials
//! library-build build --out dev-stick/library tools/library-build/out/packs/essentials
//! library-build check fixtures/library/seed
//! library-build search --index dev-stick/library/index "water purification"
//! library-build embed --index dev-stick/library/index/essentials.sqlite \
//!     --engine dev-stick/bin/macos/engine-metal/llama-server \
//!     --model-file dev-stick/models/bge-small-en-v1.5-q8_0.gguf --model-id bge-small-en-v1.5-q8_0 \
//!     --query-prefix "Represent this sentence for searching relevant passages: "
//! library-build split --index old/library.sqlite --vectors old/vectors.bin --out dev-stick/library/index
//! library-build fallback --library dev-stick/library --out "dev-stick/Read Without the App"
//! ```
//!
//! `build` writes one index file per pack (`<out>/index/<pack>.sqlite`) and `embed`
//! one vector file per index file (`<pack>.vectors.bin`). `split` turns an older
//! single `library.sqlite` and its `vectors.bin` into those files without reading
//! the pack sources again.
//!
//! The input format and output layout are documented in `prepstick_library::build`.
//! Sources are listed in `fetch.rs` and `docs/library-sources.md`.

use std::path::PathBuf;
use std::time::Instant;

use anyhow::Result;
use clap::{Parser, Subcommand};
use prepstick_library::build;

mod dailymed;
mod embed;
mod fallback;
mod fetch;
mod gov;
mod gutenberg;
mod html;
mod http;
mod medlineplus;
mod pack;
mod pdf;
mod scan;
mod sources;
mod zim;

#[derive(Parser)]
#[command(
    name = "library-build",
    about = "Build Prep Stick library packs and the search index"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build `<out>/index/<pack>.sqlite` for each pack, `<out>/packs/<pack>-<date>/`,
    /// and `<out>/LICENSES.md`. Other packs' index files in `<out>/index/` are kept.
    Build {
        /// Output folder (the stick's `library/` folder).
        #[arg(long)]
        out: PathBuf,
        /// Pack folders, each with a pack.toml or pack.json and *.md articles.
        #[arg(required = true)]
        packs: Vec<PathBuf>,
        /// Leave the article markdown out of `<out>/packs/` (a stick reads only the
        /// index; keep the copies in a library that later builds stick indexes).
        #[arg(long)]
        no_article_copies: bool,
    },
    /// Write `<out>/LICENSES.md` (and `LICENSES-<pack>.md` for very large packs) for
    /// these pack folders only, without touching the index. For a stick that keeps
    /// some of a library's packs.
    Licenses {
        /// Output folder (the stick's `library/` folder).
        #[arg(long)]
        out: PathBuf,
        /// Pack folders with their article markdown.
        #[arg(required = true)]
        packs: Vec<PathBuf>,
    },
    /// Parse and check pack folders without writing anything.
    Check {
        #[arg(required = true)]
        packs: Vec<PathBuf>,
    },
    /// Fetch an upstream source into a pack folder.
    Fetch {
        /// army, fema, usda, peace-corps, usda-garden, ready-gov, epa, cdc, first-aid, medlineplus,
        /// dailymed, wikimed, wikipedia, gutenberg (the self-reliance pack: --pack self-reliance).
        source: String,
        /// Pack folder to write into (several sources can share one pack).
        #[arg(long)]
        out: PathBuf,
        /// Pack id written to pack.toml.
        #[arg(long, default_value = "essentials")]
        pack: String,
        /// Pack display name.
        #[arg(long, default_value = "Essentials")]
        pack_name: String,
        /// Pack date (YYYY-MM-DD); defaults to today.
        #[arg(long)]
        date: Option<String>,
        /// ZIM file for wikimed and wikipedia.
        #[arg(long)]
        zim: Option<PathBuf>,
        /// Stop after this many ZIM articles (0 = all).
        #[arg(long, default_value_t = 0)]
        limit: usize,
        /// Work folder for the download cache and the libzim venv.
        #[arg(long)]
        work: Option<PathBuf>,
        /// Leave out the pictures of HTML pages (Ready.gov, CDC, EPA).
        #[arg(long)]
        no_images: bool,
        /// Skip ZIM articles whose source URL is already in this pack folder
        /// (repeatable). The Full Wikipedia pack skips the WikiMed articles of Essentials.
        #[arg(long)]
        skip_urls_in: Vec<PathBuf>,
        /// gutenberg: print each book text's SHA-256 (a `"sha256"` entry for the source
        /// list, written after the text is reviewed). Books without a matching hash are
        /// skipped.
        #[arg(long)]
        record_hashes: bool,
    },
    /// Embed every passage of a built index file (writes `<pack>.vectors.bin` beside
    /// `<pack>.sqlite`, for hybrid search).
    Embed(embed::EmbedArgs),
    /// Split an older single index (`library.sqlite`, and its `vectors.bin`) into one
    /// index file and one vector file per pack, without the pack sources.
    Split {
        /// The older index (`library/index/library.sqlite`).
        #[arg(long)]
        index: PathBuf,
        /// Its vector file (`library/index/vectors.bin`); its records are copied
        /// under the new passage ids.
        #[arg(long)]
        vectors: Option<PathBuf>,
        /// Folder for `<pack>.sqlite` and `<pack>.vectors.bin`.
        #[arg(long)]
        out: PathBuf,
        /// Only these packs (repeatable). Default: every pack.
        #[arg(long)]
        pack: Vec<String>,
    },
    /// Write the "Read Without the App" folder: plain HTML pages for the Quick Topics
    /// and their articles with pictures, and the original PDFs, for a computer where the
    /// app will not start (no scripts, no network; see docs/fallback-folder.md).
    Fallback(fallback::FallbackArgs),
    /// Search a built index and print the top passages with timings.
    Search {
        /// The index folder (`library/index`) or one index file.
        #[arg(long)]
        index: PathBuf,
        #[arg(short, default_value_t = 5)]
        n: usize,
        #[arg(required = true)]
        queries: Vec<String>,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Build {
            out,
            packs,
            no_article_copies,
        } => {
            let t = Instant::now();
            let report = build::build_library_with(
                &packs,
                &out,
                &build::BuildOptions {
                    copy_articles: !no_article_copies,
                    ..Default::default()
                },
            )?;
            println!("built in {:.0} s", t.elapsed().as_secs_f64());
            println!("{}", report.summary());
            for f in &report.index_files {
                println!("index: {}", f.display());
            }
            println!("licenses: {}", report.licenses.display());
            let others: Vec<_> = prepstick_library::bundled::pack_index_files(&report.index)?
                .into_iter()
                .filter(|f| !report.index_files.contains(f))
                .collect();
            if !others.is_empty() {
                println!(
                    "note: {} also holds {}; the app opens them too, but LICENSES.md lists only the packs of this build (run library-build licenses with every pack folder)",
                    report.index.display(),
                    others
                        .iter()
                        .filter_map(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
        }
        Command::Licenses { out, packs } => {
            let path = build::write_licenses_for(&packs, &out, build::LICENSE_LIST_INLINE_MAX)?;
            println!("licenses: {}", path.display());
        }
        Command::Check { packs } => {
            for dir in &packs {
                let p = build::load_pack(dir)?;
                println!("{}: {} articles, ok", p.manifest.id, p.articles.len());
            }
        }
        Command::Fetch {
            source,
            out,
            pack,
            pack_name,
            date,
            zim,
            limit,
            work,
            no_images,
            skip_urls_in,
            record_hashes,
        } => fetch::fetch(&fetch::FetchArgs {
            source,
            out,
            pack,
            pack_name,
            date: date.unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string()),
            zim,
            limit,
            work: work.unwrap_or_else(fetch::default_work_dir),
            no_images,
            skip_urls_in,
            record_hashes,
        })?,
        Command::Embed(args) => embed::embed(args)?,
        Command::Fallback(args) => {
            let t = Instant::now();
            let r = fallback::run(&args)?;
            println!(
                "fallback built in {:.0} s: {}",
                t.elapsed().as_secs_f64(),
                args.out.display()
            );
            for tp in &r.topics {
                println!(
                    "  {}: {} articles{}",
                    tp.label,
                    tp.articles,
                    tp.category
                        .as_deref()
                        .map(|c| format!(" (category {c})"))
                        .unwrap_or_default()
                );
            }
            println!(
                "{} articles, {} pictures ({:.1} MB), {} PDFs ({:.1} MB), {} files, {:.1} MB in all (budget {} MB)",
                r.articles,
                r.images,
                r.image_bytes as f64 / 1e6,
                r.pdfs.len(),
                r.pdf_bytes as f64 / 1e6,
                r.files,
                r.bytes as f64 / 1e6,
                args.budget_mb
            );
        }
        Command::Split {
            index,
            vectors,
            out,
            pack,
        } => {
            let t = Instant::now();
            let done =
                prepstick_library::split::split_index(&index, vectors.as_deref(), &out, &pack)?;
            println!("split in {:.0} s", t.elapsed().as_secs_f64());
            for p in done {
                println!(
                    "{}: {} articles, {} passages, {}{}",
                    p.pack,
                    p.articles,
                    p.passages,
                    p.index.display(),
                    p.vectors
                        .map(|(f, n)| format!(", {n} vectors in {}", f.display()))
                        .unwrap_or_default()
                );
            }
        }
        Command::Search { index, n, queries } => {
            let docs = std::env::temp_dir().join(format!(
                "library-build-search-{}.sqlite",
                std::process::id()
            ));
            let lib = prepstick_library::Library::open(&index, &docs)?;
            for q in &queries {
                let t = Instant::now();
                let hits = lib.search(q, n)?;
                println!("\n## {q} ({} ms)", t.elapsed().as_millis());
                for h in hits {
                    println!(
                        "- {:.2} {} [{}#{}] {}",
                        h.score,
                        h.title,
                        h.article_id,
                        h.passage,
                        h.text.replace('\n', " ")
                    );
                }
            }
            drop(lib);
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", docs.display()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn builds_the_seed_fixture() {
        let seed = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library/seed");
        let out = tempfile::tempdir().unwrap();
        let report = build::build_library(&[seed], out.path()).unwrap();
        assert_eq!(
            report.index_files,
            vec![out.path().join("index/seed.sqlite")]
        );
        assert!(report.index_files[0].is_file());
        assert!(out.path().join("packs/seed-2026-11-05/pack.toml").is_file());
        // The seed pack is not essentials, so its credits are in its own file.
        let lic = std::fs::read_to_string(out.path().join("LICENSES-seed.md")).unwrap();
        assert!(lic.contains("https://www.ready.gov/water"));
        assert!(lic.contains("Courtesy of MedlinePlus from the National Library of Medicine"));

        let lib = prepstick_library::Library::open(&report.index, &out.path().join("docs.sqlite"))
            .unwrap();
        let hits = lib
            .search("how much bleach per gallon of water", 5)
            .unwrap();
        assert!(!hits.is_empty());
        assert!(hits.iter().any(
            |h| h.article_id == "epa-emergency-disinfection-drinking-water"
                || h.article_id == "ready-gov-water"
        ));
    }
}
