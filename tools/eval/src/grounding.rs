//! `eval grounding`: re-score stored answers against the passages the model saw,
//! to measure the sources threshold (`prepstick_library::citations`).
//!
//! Run files store tool labels, not arguments. Searches are replayed from the query
//! in the label (cut at 60 characters, as the label shows it). A `read_article`
//! event is replayed as a read of the next article the stored answer cited that this
//! replay has not read yet, at its cited passage, or else the top hit of the latest
//! search. That is an approximation of what the model read; live runs log the exact
//! scores (`grounding:` lines in `data/logs/prepstick.log`).

use std::collections::HashSet;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Args;
use prepstick_library::Library;
use prepstick_library::citations::{CitationTracker, WordWeights, content_words, weighted_overlap};
use prepstick_library::tools;
use serde_json::json;

use crate::types::RunFile;

#[derive(Debug, Args)]
pub struct GroundingArgs {
    /// The library index the runs used (library/index/, or one index file).
    #[arg(long)]
    pub library: PathBuf,
    /// Run files to re-score.
    #[arg(required = true)]
    pub runs: Vec<PathBuf>,
}

pub fn grounding(args: GroundingArgs) -> Result<()> {
    let tmp = std::env::temp_dir().join(format!("prepstick-grounding-{}", std::process::id()));
    std::fs::create_dir_all(&tmp)?;
    let lib = Library::open(&args.library, &tmp.join("documents.sqlite"))
        .with_context(|| format!("opening {}", args.library.display()))?;
    println!(
        "run\tquestion\tkind\told_general\tbest_score\tdistinctive\tbest_article\tsource\tview_score\tcited_now"
    );
    for path in &args.runs {
        let text = std::fs::read_to_string(path)?;
        let run: RunFile =
            serde_json::from_str(&text).with_context(|| format!("reading {}", path.display()))?;
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        for r in &run.results {
            let answer = r.stored_answer.clone().unwrap_or_else(|| r.answer.clone());
            let tracker = replay(&lib, r);
            let report = tracker.grounding(&lib, &answer)?;
            let best = report.iter().cloned().max_by(|a, b| {
                (a.score, a.distinctive)
                    .partial_cmp(&(b.score, b.distinctive))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let cited: Vec<String> = report
                .iter()
                .filter(|g| g.is_source())
                .map(|g| g.article_id.clone())
                .collect();
            // For comparison: the whole text of one tool result (a read window).
            let words = content_words(&answer);
            let weights = WordWeights::from_library(&lib, &words);
            let mut view_best = 0.0f64;
            let views: HashSet<usize> = tracker.shown().iter().map(|p| p.view).collect();
            for v in views {
                let text: String = tracker
                    .shown()
                    .iter()
                    .filter(|p| p.view == v)
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                view_best = view_best.max(weighted_overlap(&words, &text, &weights).0);
            }
            let (score, distinctive, article, source) = match &best {
                Some(g) => (g.score, g.distinctive, g.article_id.clone(), g.is_source()),
                None => (0.0, 0, String::new(), false),
            };
            println!(
                "{name}\t{}\t{}\t{}\t{score:.3}\t{distinctive}\t{article}\t{source}\t{view_best:.3}\t{}",
                r.id,
                r.kind,
                r.general_answer,
                cited.join(",")
            );
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(())
}

fn replay(lib: &Library, r: &crate::types::QuestionResult) -> CitationTracker {
    let mut t = CitationTracker::new();
    let mut last_top: Option<(String, u32)> = None;
    let mut read: HashSet<String> = HashSet::new();
    let cited: Vec<(String, Option<u64>)> = r
        .sources
        .iter()
        .filter_map(|s| {
            Some((
                s.get("article_id")?.as_str()?.to_string(),
                s.get("passage").and_then(|p| p.as_u64()),
            ))
        })
        .collect();
    for ev in &r.tools {
        match ev.name.as_str() {
            tools::SEARCH_LIBRARY => {
                let q = ev
                    .label
                    .trim_start_matches("Searching the library for “")
                    .trim_end_matches('”')
                    .trim_end_matches('…')
                    .to_string();
                let before = t.shown().len();
                tools::execute(
                    lib,
                    &mut t,
                    tools::SEARCH_LIBRARY,
                    &json!({ "query": q }).to_string(),
                );
                last_top = t
                    .shown()
                    .get(before)
                    .map(|p| (p.article_id.clone(), p.passage));
            }
            tools::READ_ARTICLE => {
                let next = cited
                    .iter()
                    .find(|(id, _)| !read.contains(id))
                    .cloned()
                    .or_else(|| last_top.clone().map(|(id, p)| (id, Some(p as u64))));
                if let Some((id, p)) = next {
                    read.insert(id.clone());
                    let args = match p {
                        Some(p) => json!({ "id": id, "passage": p }),
                        None => json!({ "id": id }),
                    };
                    tools::execute(lib, &mut t, tools::READ_ARTICLE, &args.to_string());
                }
            }
            // no_library_match is not replayed: the score is wanted either way, and
            // the old_general column shows what the app decided.
            _ => {}
        }
    }
    t
}
