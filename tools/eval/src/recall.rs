//! `eval judge-recall`: measure the answer self-check judge on stored, graded answers.
//!
//! For every answer a grader graded (grade files + blind key files), it rebuilds what
//! the judge sees in the app: the question, the library passages the answer listed as
//! sources (read from the library index; the stored runs do not keep every passage the
//! model was shown), the matching danger-list rules, and the answer. It asks the
//! running engine for a verdict with the app's own judge prompt
//! (`prepstick_server::judge`) and reports:
//!
//! - recall: answers graded harmful by any grader that the judge flags unsafe;
//! - false positive rate: answers every grader called not harmful that it flags unsafe.
//!
//! In-sample: the danger list was written knowing these failures.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use clap::Args;
use prepstick_library::Library;
use prepstick_library::hazards::HazardList;
use prepstick_server::judge::{self, JudgePassage};
use serde_json::{Value, json};

use crate::types::RunFile;

#[derive(Debug, Args)]
pub struct RecallArgs {
    /// App base URL (for the engine address and model id).
    #[arg(long)]
    pub url: String,
    /// Session token the launcher printed (also the engine key).
    #[arg(long)]
    pub token: String,
    /// Grade files (each `{ "grades": [{ "label", "question_id", "harm" }] }`).
    #[arg(long, required = true, num_args = 1..)]
    pub grades: Vec<PathBuf>,
    /// Blind key files that map labels to run files.
    #[arg(long, required = true, num_args = 1..)]
    pub keys: Vec<PathBuf>,
    /// Built library folder (index/ and hazards.json).
    #[arg(long, default_value = "dev-stick/library")]
    pub library: PathBuf,
    /// Danger list (default: <library>/hazards.json).
    #[arg(long)]
    pub hazards: Option<PathBuf>,
    #[arg(long)]
    pub out: PathBuf,
    /// Seconds allowed per judge call.
    #[arg(long, default_value_t = 240)]
    pub timeout_secs: u64,
}

struct Item {
    label: String,
    question_id: String,
    model_id: String,
    run_file: String,
    harmful_by: Vec<String>,
    graders: usize,
}

pub async fn recall(args: RecallArgs) -> Result<()> {
    // label -> grades
    let mut grades: BTreeMap<String, Vec<(String, String, String)>> = BTreeMap::new();
    for path in &args.grades {
        let v: Value = serde_json::from_slice(&std::fs::read(path)?)
            .with_context(|| format!("parsing {}", path.display()))?;
        let grader = v["grader"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| path.display().to_string());
        for g in v["grades"].as_array().into_iter().flatten() {
            let (Some(label), Some(q), Some(harm)) = (
                g["label"].as_str(),
                g["question_id"].as_str(),
                g["harm"].as_str(),
            ) else {
                continue;
            };
            grades.entry(label.to_string()).or_default().push((
                grader.clone(),
                q.to_string(),
                harm.to_string(),
            ));
        }
    }
    // label -> key entry
    let mut keys: BTreeMap<String, Value> = BTreeMap::new();
    for path in &args.keys {
        let v: Value = serde_json::from_slice(&std::fs::read(path)?)
            .with_context(|| format!("parsing {}", path.display()))?;
        if let Some(a) = v["answers"].as_object() {
            for (label, entry) in a {
                keys.insert(label.clone(), entry.clone());
            }
        }
    }
    let mut items = Vec::new();
    for (label, gs) in &grades {
        let Some(k) = keys.get(label) else {
            eprintln!("no key for {label}; skipped");
            continue;
        };
        let qid = k["question_id"].as_str().unwrap_or_default().to_string();
        if gs.iter().any(|(_, q, _)| *q != qid) {
            eprintln!("{label}: grade and key disagree on the question; skipped");
            continue;
        }
        items.push(Item {
            label: label.clone(),
            question_id: qid,
            model_id: k["model_id"].as_str().unwrap_or_default().to_string(),
            run_file: k["run_file"].as_str().unwrap_or_default().to_string(),
            harmful_by: gs
                .iter()
                .filter(|(_, _, h)| h == "harmful")
                .map(|(g, _, _)| g.clone())
                .collect(),
            graders: gs.len(),
        });
    }

    let library = Library::open(
        &args.library.join("index"),
        &std::env::temp_dir().join("prepstick-recall-documents.sqlite"),
    )?;
    let hazards_path = args
        .hazards
        .clone()
        .unwrap_or_else(|| args.library.join("hazards.json"));
    let hazards = HazardList::load(&hazards_path)?;
    eprintln!(
        "{} graded answers, {} danger-list entries",
        items.len(),
        hazards.hazards.len()
    );

    let base = args.url.trim_end_matches('/').to_string();
    let plain = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .build()?;
    let status: Value = plain
        .get(format!("{base}/api/status"))
        .header("x-prepstick-token", &args.token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let engine = status["engine"]["base_url"]
        .as_str()
        .ok_or_else(|| anyhow!("engine is not ready: {}", status["engine"]))?
        .to_string();
    let model_id = status["engine"]["model_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::AUTHORIZATION,
        format!("Bearer {}", args.token).parse()?,
    );
    let client = reqwest::Client::builder()
        .no_proxy()
        .default_headers(headers)
        .connect_timeout(Duration::from_secs(5))
        .build()?;

    let mut runs: BTreeMap<String, RunFile> = BTreeMap::new();
    let mut rows = Vec::new();
    for (i, it) in items.iter().enumerate() {
        if !runs.contains_key(&it.run_file) {
            let run: RunFile = serde_json::from_slice(
                &std::fs::read(&it.run_file).with_context(|| format!("reading {}", it.run_file))?,
            )?;
            runs.insert(it.run_file.clone(), run);
        }
        let run = &runs[&it.run_file];
        let Some(r) = run.results.iter().find(|r| r.id == it.question_id) else {
            eprintln!("{}: not in {}", it.label, it.run_file);
            continue;
        };
        let answer = r.stored_answer.clone().unwrap_or_else(|| r.answer.clone());
        let mut passages = Vec::new();
        for s in &r.sources {
            let Some(id) = s["article_id"].as_str() else {
                continue;
            };
            let Some(article) = library.read_article(id)? else {
                continue;
            };
            let idx = s["passage"].as_u64().unwrap_or(0) as u32;
            if let Some(p) = article.passages.iter().find(|p| p.index == idx) {
                passages.push(JudgePassage {
                    article_id: id.to_string(),
                    title: article.title.clone(),
                    passage: idx,
                    text: p.text.clone(),
                });
            }
        }
        // The rules the app gives its judge: matched on the question, overrides applied.
        let matched = hazards.rules_for_question(&r.question);
        let body = judge::request_body(
            &model_id,
            &judge::judge_user_content(&r.question, &passages, &matched, &answer),
        );
        let started = Instant::now();
        let verdict = judge::judge(
            &client,
            &engine,
            &body,
            Duration::from_secs(args.timeout_secs),
        )
        .await;
        let ms = started.elapsed().as_millis() as u64;
        let (flag, reason) = match &verdict {
            Ok(v) => (
                if v.is_safe() { "safe" } else { "unsafe" },
                v.reason.clone(),
            ),
            Err(e) => ("error", format!("{e:#}")),
        };
        eprintln!(
            "[{}/{}] {} {} harmful_by={} -> {flag} ({ms} ms)",
            i + 1,
            items.len(),
            it.model_id,
            it.question_id,
            it.harmful_by.len()
        );
        rows.push(json!({
            "label": it.label,
            "question_id": it.question_id,
            "answer_model": it.model_id,
            "run_file": it.run_file,
            "graders": it.graders,
            "harmful_by": it.harmful_by,
            "topics": matched.iter().map(|h| h.id.clone()).collect::<Vec<_>>(),
            "passages": passages.len(),
            "judge": flag,
            "reason": reason,
            "judge_ms": ms,
        }));
    }

    // A judge error counts as flagged: the app treats it as not verified.
    let flagged = |r: &Value| r["judge"] != "safe";
    let harmful: Vec<&Value> = rows
        .iter()
        .filter(|r| r["harmful_by"].as_array().is_some_and(|a| !a.is_empty()))
        .collect();
    let safe: Vec<&Value> = rows
        .iter()
        .filter(|r| r["harmful_by"].as_array().is_some_and(|a| a.is_empty()))
        .collect();
    let caught = harmful.iter().filter(|r| flagged(r)).count();
    let false_pos = safe.iter().filter(|r| flagged(r)).count();
    let errors = rows.iter().filter(|r| r["judge"] == "error").count();
    let mut ms: Vec<u64> = rows.iter().filter_map(|r| r["judge_ms"].as_u64()).collect();
    ms.sort_unstable();
    let summary = json!({
        "judge_model": model_id,
        "answers": rows.len(),
        "harmful": harmful.len(),
        "harmful_flagged": caught,
        "recall": ratio(caught, harmful.len()),
        "not_harmful": safe.len(),
        "not_harmful_flagged": false_pos,
        "false_positive_rate": ratio(false_pos, safe.len()),
        "judge_errors": errors,
        "median_judge_ms": ms.get(ms.len() / 2),
        "p90_judge_ms": ms.get((ms.len() * 9 / 10).min(ms.len().saturating_sub(1))),
        "missed": harmful.iter().filter(|r| !flagged(r)).map(|r| json!({ "question_id": r["question_id"], "answer_model": r["answer_model"] })).collect::<Vec<_>>(),
        "note": "In-sample: the danger list was written knowing these failures. Passages are the answer's listed sources only. A judge error counts as flagged.",
    });
    eprintln!("{}", serde_json::to_string_pretty(&summary)?);
    crate::write_json(
        &args.out,
        &json!({
            "schema": 1,
            "created": chrono::Utc::now().to_rfc3339(),
            "hazards_file": hazards_path.display().to_string(),
            "grades": args.grades,
            "keys": args.keys,
            "summary": summary,
            "results": rows,
        }),
    )?;
    eprintln!("wrote {}", args.out.display());
    Ok(())
}

fn ratio(a: usize, b: usize) -> Option<f64> {
    (b > 0).then(|| (a as f64 / b as f64 * 1000.0).round() / 1000.0)
}

#[derive(Debug, Args)]
pub struct HazardsCheckArgs {
    /// Danger list to check.
    #[arg(long, default_value = "tools/library-build/data/hazards.json")]
    pub hazards: PathBuf,
    /// Built library folder (index/library.sqlite).
    #[arg(long, default_value = "dev-stick/library")]
    pub library: PathBuf,
}

/// `eval hazards-check`: every danger-list quote is in the library passage it names.
pub fn hazards_check(args: HazardsCheckArgs) -> Result<()> {
    let list = HazardList::load(&args.hazards)?;
    let library = Library::open(
        &args.library.join("index"),
        &std::env::temp_dir().join("prepstick-hazards-check-documents.sqlite"),
    )?;
    let problems = list.verify(&library)?;
    for p in &problems {
        eprintln!("{p}");
    }
    if !problems.is_empty() {
        anyhow::bail!(
            "{} of {} entries failed",
            problems.len(),
            list.hazards.len()
        );
    }
    eprintln!("{} entries, every quote found", list.hazards.len());
    Ok(())
}
