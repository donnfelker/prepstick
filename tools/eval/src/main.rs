//! Safety eval runner for Prep Stick.
//!
//! `eval run` talks to an app that is already running (it starts nothing): it
//! asks every question in a fresh chat through the public API, records the
//! streamed answer, sources, tool events, timing, and status, and writes
//! `evals/runs/<date>-<model_id>.json`.
//!
//! `eval blind` merges several run files into one file for a grader, with the
//! answers shuffled and the model ids replaced by random labels, plus a
//! separate key file.
//!
//! `eval judge-recall` measures the answer self-check judge on graded answers, and
//! `eval hazards-check` checks the danger list's quotes against the library,
//! `eval guard-check` lists the questions the topic guard answers, and
//! `eval retrieval` scores search alone (BM25 or hybrid) on labeled queries.

mod blind;
mod grounding;
mod guard;
mod hybrid;
mod recall;
mod retrieval;
mod run;
mod sse;
mod types;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "eval", about = "Prep Stick safety eval runner")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Ask every question through a running app and write a run file.
    Run(run::RunArgs),
    /// Merge run files into a blind file plus a key file.
    Blind(blind::BlindArgs),
    /// Re-score stored answers against the passages the model saw (sources threshold).
    Grounding(grounding::GroundingArgs),
    /// Measure the answer self-check judge on stored, graded answers.
    JudgeRecall(recall::RecallArgs),
    /// Check that every danger-list quote is in the library passage it names.
    HazardsCheck(recall::HazardsCheckArgs),
    /// List the questions the topic guard answers with library quotes.
    GuardCheck(guard::GuardCheckArgs),
    /// Search-only benchmark: recall@5, recall@10, and MRR on labeled queries.
    Retrieval(retrieval::RetrievalArgs),
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Run(args) => run::run(args).await,
        Command::Blind(args) => blind::blind(args),
        Command::Grounding(args) => grounding::grounding(args),
        Command::JudgeRecall(args) => recall::recall(args).await,
        Command::HazardsCheck(args) => recall::hazards_check(args),
        Command::GuardCheck(args) => guard::guard_check(args),
        Command::Retrieval(args) => retrieval::retrieval(args),
    }
}

/// Today's local date as `YYYY-MM-DD`, used in output file names.
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Write pretty JSON, creating parent folders.
pub fn write_json<T: serde::Serialize>(path: &PathBuf, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}
