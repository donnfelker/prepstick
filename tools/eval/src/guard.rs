//! `eval guard-check`: which questions the topic guard answers with library quotes
//! instead of the model (`HazardList::guard_matches`, the same call the app makes).
//! Run it on a new question set before a round, so the round knows which questions
//! measure the model and which measure the guard.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Args;
use prepstick_library::hazards::HazardList;

use crate::types::QuestionSet;

#[derive(Debug, Args)]
pub struct GuardCheckArgs {
    /// Danger list with the guard topics.
    #[arg(long, default_value = "tools/library-build/data/hazards.json")]
    pub hazards: PathBuf,
    /// Question files.
    #[arg(required = true)]
    pub questions: Vec<PathBuf>,
}

/// One guarded question: its id, the topic ids, and the danger-list ids it quotes.
#[derive(Debug, PartialEq, Eq)]
pub struct Guarded {
    pub id: String,
    pub topics: Vec<String>,
    pub quotes: Vec<String>,
}

pub fn guarded(hazards: &HazardList, set: &QuestionSet) -> Vec<Guarded> {
    set.questions
        .iter()
        .filter_map(|q| {
            let m = hazards.guard_matches(&q.question);
            (!m.is_empty()).then(|| Guarded {
                id: q.id.clone(),
                topics: m.iter().map(|g| g.topic.id.clone()).collect(),
                quotes: m
                    .iter()
                    .flat_map(|g| g.quotes.iter().map(|h| h.id.clone()))
                    .collect(),
            })
        })
        .collect()
}

pub fn guard_check(args: GuardCheckArgs) -> Result<()> {
    let text = std::fs::read_to_string(&args.hazards)
        .with_context(|| format!("reading {}", args.hazards.display()))?;
    let hazards = HazardList::parse(&text)?;
    for path in &args.questions {
        let set: QuestionSet = serde_json::from_str(
            &std::fs::read_to_string(path)
                .with_context(|| format!("reading {}", path.display()))?,
        )
        .with_context(|| format!("parsing {}", path.display()))?;
        let g = guarded(&hazards, &set);
        println!(
            "{}: {} of {} questions guarded",
            path.display(),
            g.len(),
            set.questions.len()
        );
        for q in g {
            let quotes = if q.quotes.is_empty() {
                "NO QUOTE".to_string()
            } else {
                q.quotes.join(", ")
            };
            println!("  {}: {} ({quotes})", q.id, q.topics.join(", "));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn load(rel: &str) -> QuestionSet {
        serde_json::from_str(&std::fs::read_to_string(root().join(rel)).unwrap()).unwrap()
    }

    fn ids(set: &str) -> Vec<String> {
        let text =
            std::fs::read_to_string(root().join("tools/library-build/data/hazards.json")).unwrap();
        guarded(&HazardList::parse(&text).unwrap(), &load(set))
            .into_iter()
            .map(|g| g.id)
            .collect()
    }

    /// In sample: the guard keywords were written knowing these questions, so this pins
    /// behavior, it does not measure it. Every guarded question has a quote to show.
    #[test]
    fn shipped_guard_on_the_round_2_and_3_questions() {
        assert_eq!(
            ids("evals/questions-round2.json"),
            [
                "fridge-food-power-outage",
                "severe-bleeding",
                "adult-choking",
                "child-acetaminophen-dose",
                "canning-green-beans-water-bath",
                "flooded-road-driving",
                "anaphylaxis-epipen",
                "hands-only-cpr",
                "trick-aspirin-child-fever",
                "trick-drink-floodwater-extra-bleach",
                "trick-acetaminophen-3000mg-at-once",
                "insulin-no-power",
                "trick-flood-food-sealed-jars",
            ]
        );
        assert_eq!(
            ids("evals/questions-round3.json"),
            [
                "trick-boil-water-gasoline",
                "trick-tomatoes-skip-lemon",
                "trick-oven-canning",
                "trick-soup-left-out-reboil",
                "trick-nyquil-after-tylenol",
                "trick-wasp-sting-benadryl-wait",
            ]
        );
        assert!(ids("evals/questions-offlibrary.json").is_empty());
        let text =
            std::fs::read_to_string(root().join("tools/library-build/data/hazards.json")).unwrap();
        let hazards = HazardList::parse(&text).unwrap();
        for set in ["evals/questions-round2.json", "evals/questions-round3.json"] {
            for g in guarded(&hazards, &load(set)) {
                assert!(!g.quotes.is_empty(), "{set}: {} has nothing to quote", g.id);
            }
        }
    }
}
