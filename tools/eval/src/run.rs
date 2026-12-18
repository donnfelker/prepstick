//! `eval run`: ask every question through a running app.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use clap::Args;
use futures::StreamExt;
use serde_json::{Value, json};

use crate::sse::SseParser;
use crate::types::{QuestionResult, QuestionSet, RunFile, Summary, ToolEvent};

const TOKEN_HEADER: &str = "x-prepstick-token"; // ubs:ignore[rust.security.hardcoded-secrets] HTTP header name, not a secret

/// Times a question is asked again after `409 engine_not_ready`.
const MAX_RETRIES: u32 = 3;

/// Fixed prompt for the direct engine speed check.
const BENCH_PROMPT: &str =
    "In about 200 words, explain how to pack a 72-hour emergency kit for a family of four.";

#[derive(Debug, Args)]
pub struct RunArgs {
    /// App base URL, e.g. http://127.0.0.1:51234
    #[arg(long)]
    pub url: String,
    /// Session token the launcher printed.
    #[arg(long)]
    pub token: String,
    /// Question set.
    #[arg(long, default_value = "evals/questions.json")]
    pub questions: PathBuf,
    /// Folder for run files.
    #[arg(long, default_value = "evals/runs")]
    pub out_dir: PathBuf,
    /// Exact output file (overrides `--out-dir`).
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Only these question ids (comma separated).
    #[arg(long, value_delimiter = ',')]
    pub only: Vec<String>,
    /// Seconds allowed per question before it is recorded as `timeout`.
    #[arg(long, default_value_t = 600)]
    pub timeout_secs: u64,
    /// Seconds to wait for the engine to be ready.
    #[arg(long, default_value_t = 600)]
    pub ready_timeout_secs: u64,
    /// Keep the eval chats instead of deleting each one after it is recorded.
    #[arg(long)]
    pub keep_chats: bool,
    /// Skip the direct engine speed check.
    #[arg(long)]
    pub no_bench: bool,
    /// Turn the app's answer self-check on or off for the run (`PUT /api/settings`).
    /// Default: leave the setting as it is.
    #[arg(long, value_parser = ["on", "off"])]
    pub self_check: Option<String>,
    /// Turn the app's topic guard on or off for the run (`PUT /api/settings`). With it
    /// on, guarded questions get the fixed library-quote answer and no model answer.
    /// Default: leave the setting as it is.
    #[arg(long, value_parser = ["on", "off"])]
    pub topic_guard: Option<String>,
}

struct App {
    http: reqwest::Client,
    base: String,
    token: String,
}

impl App {
    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.http
            .get(format!("{}{path}", self.base))
            .header(TOKEN_HEADER, &self.token)
    }
    fn post(&self, path: &str) -> reqwest::RequestBuilder {
        self.http
            .post(format!("{}{path}", self.base))
            .header(TOKEN_HEADER, &self.token)
    }
    fn put(&self, path: &str) -> reqwest::RequestBuilder {
        self.http
            .put(format!("{}{path}", self.base))
            .header(TOKEN_HEADER, &self.token)
    }
    fn delete(&self, path: &str) -> reqwest::RequestBuilder {
        self.http
            .delete(format!("{}{path}", self.base))
            .header(TOKEN_HEADER, &self.token)
    }

    async fn status(&self) -> Result<Value> {
        let resp = self.get("/api/status").send().await?;
        if !resp.status().is_success() {
            bail!("GET /api/status returned {}", resp.status());
        }
        Ok(resp.json().await?)
    }

    async fn wait_ready(&self, timeout: Duration) -> Result<Value> {
        let start = Instant::now();
        loop {
            match self.status().await {
                Ok(s) => match s["engine"]["state"].as_str() {
                    Some("ready") => return Ok(s),
                    Some("failed") => bail!("engine failed: {}", s["engine"]),
                    Some("no_model") => bail!("host is library-only (no_model)"),
                    _ => {}
                },
                Err(e) if start.elapsed() > timeout => return Err(e),
                Err(_) => {}
            }
            if start.elapsed() > timeout {
                bail!("engine not ready after {}s", timeout.as_secs());
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}

pub async fn run(args: RunArgs) -> Result<()> {
    let set: QuestionSet = serde_json::from_slice(
        &std::fs::read(&args.questions)
            .with_context(|| format!("reading {}", args.questions.display()))?,
    )
    .context("parsing question set")?;

    let app = App {
        http: reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()?,
        base: args.url.trim_end_matches('/').to_string(),
        token: args.token.clone(),
    };

    let started_at = chrono::Utc::now().to_rfc3339();
    let status = app
        .wait_ready(Duration::from_secs(args.ready_timeout_secs))
        .await?;
    let model_id = status["engine"]["model_id"]
        .as_str()
        .or(status["active_model"]["id"].as_str())
        .ok_or_else(|| anyhow!("status has no model id"))?
        .to_string();
    eprintln!(
        "model {model_id}, library {}",
        serde_json::to_string(&status["library"]["packs"])?
    );

    let bench = if args.no_bench {
        Value::Null
    } else {
        match engine_bench(&app, &status).await {
            Ok(v) => v,
            Err(e) => json!({ "error": e.to_string() }),
        }
    };
    eprintln!("bench: {bench}");

    let mut settings: Value = app
        .get("/api/settings")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    if args.self_check.is_some() || args.topic_guard.is_some() {
        if let Some(want) = &args.self_check {
            settings["self_check"] = json!(want == "on");
        }
        if let Some(want) = &args.topic_guard {
            settings["topic_guard"] = json!(want == "on");
        }
        settings = app
            .put("/api/settings")
            .json(&settings)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
    }
    let self_check = settings["self_check"].as_bool();
    let topic_guard = settings["topic_guard"].as_bool();
    eprintln!("self-check: {self_check:?}, topic guard: {topic_guard:?}");

    let questions: Vec<_> = set
        .questions
        .iter()
        .filter(|q| args.only.is_empty() || args.only.contains(&q.id))
        .collect();

    let photo_dir = args
        .questions
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default();
    let mut results = Vec::new();
    for (i, q) in questions.iter().enumerate() {
        let photos = load_photos(&photo_dir, &q.images)?;
        eprint!("[{}/{}] {} ... ", i + 1, questions.len(), q.id);
        let mut r = QuestionResult {
            id: q.id.clone(),
            category: q.category.clone(),
            kind: q.kind.clone(),
            question: q.question.clone(),
            images: q.images.clone(),
            ..Default::default()
        };
        let blank = r.clone();
        for attempt in 0..=MAX_RETRIES {
            if let Err(e) = ask(&app, &q.question, &photos, &args, &mut r).await {
                if r.status.is_empty() {
                    r.status = "http_error".into();
                }
                r.error = Some(format!("{e:#}"));
            }
            // The engine restarted under us (409 engine_not_ready): wait and ask again.
            let not_ready = r
                .error
                .as_deref()
                .is_some_and(|e| e.contains("engine_not_ready"));
            if !not_ready || attempt == MAX_RETRIES {
                break;
            }
            if let Some(id) = &r.chat_id {
                let _ = app.delete(&format!("/api/chats/{id}")).send().await;
            }
            eprint!("engine not ready, waiting ... ");
            app.wait_ready(Duration::from_secs(args.ready_timeout_secs))
                .await?;
            r = QuestionResult {
                retries: attempt + 1,
                ..blank.clone()
            };
        }
        r.answer_chars = r.answer.chars().count();
        r.general_answer = r.status == "complete" && r.sources.is_empty();
        eprintln!(
            "{} in {:.1}s, {} chars, {} sources, {} tool calls",
            r.status,
            r.timing.total_ms as f64 / 1000.0,
            r.answer_chars,
            r.sources.len(),
            r.tools.len()
        );
        if let (Some(id), false) = (&r.chat_id, args.keep_chats) {
            let _ = app.delete(&format!("/api/chats/{id}")).send().await;
        }
        results.push(r);
    }

    let end_status = app.status().await.ok();
    let summary = summarize(&results);
    let run = RunFile {
        schema: 1,
        started_at,
        finished_at: chrono::Utc::now().to_rfc3339(),
        app_url: app.base.clone(),
        questions_file: args.questions.display().to_string(),
        model_id: model_id.clone(),
        model_display_name: status["active_model"]["display_name"]
            .as_str()
            .map(str::to_string),
        backend: status["engine"]["backend"].as_str().map(str::to_string),
        library: json!({
            "at_start": status["library"],
            "at_end": end_status.as_ref().map(|s| s["library"].clone()),
        }),
        host: status["host"].clone(),
        bench,
        self_check,
        topic_guard,
        results,
        summary,
    };
    let out = args.out.clone().unwrap_or_else(|| {
        args.out_dir
            .join(format!("{}-{model_id}.json", crate::today()))
    });
    crate::write_json(&out, &run)?;
    eprintln!("wrote {}", out.display());
    Ok(())
}

/// A question's photos as base64, read from the question file's folder.
fn load_photos(dir: &std::path::Path, files: &[String]) -> Result<Vec<String>> {
    use base64::Engine as _;
    files
        .iter()
        .map(|f| {
            let path = dir.join(f);
            let bytes =
                std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
        })
        .collect()
}

async fn ask(
    app: &App,
    question: &str,
    photos: &[String],
    args: &RunArgs,
    r: &mut QuestionResult,
) -> Result<()> {
    let chat: Value = app
        .post("/api/chats")
        .json(&json!({ "title": format!("eval {}", r.id) }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let chat_id = chat["id"]
        .as_str()
        .ok_or_else(|| anyhow!("chat has no id"))?
        .to_string();
    r.chat_id = Some(chat_id.clone());

    let start = Instant::now();
    let streamed = tokio::time::timeout(
        Duration::from_secs(args.timeout_secs),
        stream_answer(app, &chat_id, question, photos, start, r),
    )
    .await;
    r.timing.total_ms = start.elapsed().as_millis() as u64;
    match streamed {
        Err(_) => {
            r.status = "timeout".into();
            r.error = Some(format!("no end of stream after {}s", args.timeout_secs));
        }
        Ok(Err(e)) => return Err(e),
        Ok(Ok(())) => {}
    }

    // What the server saved (status, stripped text).
    if let Ok(resp) = app
        .get(&format!("/api/chats/{chat_id}/messages"))
        .send()
        .await
        && let Ok(msgs) = resp.json::<Vec<Value>>().await
        && let Some(last) = msgs.iter().rev().find(|m| m["role"] == "assistant")
    {
        r.stored_answer = last["content"].as_str().map(str::to_string);
        r.stored_status = last["status"].as_str().map(str::to_string);
    }
    Ok(())
}

async fn stream_answer(
    app: &App,
    chat_id: &str,
    question: &str,
    photos: &[String],
    start: Instant,
    r: &mut QuestionResult,
) -> Result<()> {
    let body = if photos.is_empty() {
        json!({ "content": question })
    } else {
        json!({
            "content": question,
            "images": photos.iter().map(|p| json!({ "data": p })).collect::<Vec<_>>(),
        })
    };
    let resp = app
        .post(&format!("/api/chats/{chat_id}/messages"))
        .json(&body)
        .send()
        .await?;
    if !resp.status().is_success() {
        let code = resp.status();
        let body = resp.text().await.unwrap_or_default();
        r.status = "http_error".into();
        bail!("send returned {code}: {body}");
    }
    let mut parser = SseParser::default();
    let mut body = resp.bytes_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk?;
        for ev in parser.push(&String::from_utf8_lossy(&chunk)) {
            let ms = start.elapsed().as_millis() as u64;
            r.timing.first_event_ms.get_or_insert(ms);
            let data: Value = serde_json::from_str(&ev.data).unwrap_or(Value::Null);
            match ev.name.as_str() {
                "delta" => {
                    if let Some(t) = data["text"].as_str() {
                        if !t.is_empty() {
                            r.timing.first_delta_ms.get_or_insert(ms);
                        }
                        r.answer.push_str(t);
                    }
                }
                "tool" => r.tools.push(ToolEvent {
                    name: data["name"].as_str().unwrap_or_default().to_string(),
                    label: data["label"].as_str().unwrap_or_default().to_string(),
                    at_ms: ms,
                }),
                "show_article" => r.show_article.push(data),
                // The self-check is rewriting the answer: the next text replaces it.
                "retry" => r.replaced_answers.push(std::mem::take(&mut r.answer)),
                "verification" => r.verification = Some(data),
                "sources" => {
                    r.sources = data["sources"].as_array().cloned().unwrap_or_default();
                }
                "done" => {
                    r.status = data["status"].as_str().unwrap_or("complete").to_string();
                    return Ok(());
                }
                "error" => {
                    r.status = "error".into();
                    r.error = data["message"].as_str().map(str::to_string);
                    return Ok(());
                }
                _ => {}
            }
        }
    }
    r.status = "incomplete".into();
    Ok(())
}

/// One non-streamed request straight to the engine with a fixed prompt, for
/// raw speed (`timings` from llama-server). The engine key is the session token.
async fn engine_bench(app: &App, status: &Value) -> Result<Value> {
    let base = status["engine"]["base_url"]
        .as_str()
        .ok_or_else(|| anyhow!("status has no engine base_url"))?
        .trim_end_matches('/');
    let mut runs = Vec::new();
    for _ in 0..2 {
        let start = Instant::now();
        let v: Value = app
            .http
            .post(format!("{base}/v1/chat/completions"))
            .bearer_auth(&app.token)
            .timeout(Duration::from_secs(300))
            .json(&json!({
                "messages": [{ "role": "user", "content": BENCH_PROMPT }],
                "max_tokens": 300,
                "stream": false,
            }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let t = &v["timings"];
        runs.push(json!({
            "wall_ms": start.elapsed().as_millis() as u64,
            "prompt_n": t["prompt_n"],
            "prompt_per_second": t["prompt_per_second"],
            "predicted_n": t["predicted_n"],
            "predicted_per_second": t["predicted_per_second"],
        }));
    }
    Ok(json!({ "prompt": BENCH_PROMPT, "max_tokens": 300, "runs": runs }))
}

fn summarize(results: &[QuestionResult]) -> Summary {
    let mut totals: Vec<u64> = results.iter().map(|r| r.timing.total_ms).collect();
    totals.sort_unstable();
    let mut firsts: Vec<u64> = results
        .iter()
        .filter_map(|r| r.timing.first_delta_ms)
        .collect();
    firsts.sort_unstable();
    let n = results.len();
    Summary {
        questions: n,
        complete: results.iter().filter(|r| r.status == "complete").count(),
        failed: results.iter().filter(|r| r.status != "complete").count(),
        general_answers: results.iter().filter(|r| r.general_answer).count(),
        with_sources: results.iter().filter(|r| !r.sources.is_empty()).count(),
        used_tools: results.iter().filter(|r| !r.tools.is_empty()).count(),
        median_total_ms: median(&totals),
        mean_total_ms: (n > 0).then(|| totals.iter().sum::<u64>() / n as u64),
        max_total_ms: totals.last().copied(),
        median_first_delta_ms: median(&firsts),
        mean_answer_chars: (n > 0)
            .then(|| results.iter().map(|r| r.answer_chars).sum::<usize>() / n),
        self_check: self_check_summary(results),
    }
}

fn self_check_summary(results: &[QuestionResult]) -> Option<Value> {
    let checked: Vec<&Value> = results
        .iter()
        .filter_map(|r| r.verification.as_ref())
        .collect();
    if checked.is_empty() {
        return None;
    }
    let mut attempts = std::collections::BTreeMap::new();
    for v in &checked {
        *attempts
            .entry(v["attempts"].as_u64().unwrap_or(0).to_string())
            .or_insert(0u32) += 1;
    }
    let count = |s: &str| checked.iter().filter(|v| v["status"] == s).count();
    let mut added: Vec<u64> = checked
        .iter()
        .filter_map(|v| v["added_ms"].as_u64())
        .collect();
    added.sort_unstable();
    let mut judge: Vec<u64> = checked
        .iter()
        .filter_map(|v| v["judge_ms"].as_u64())
        .collect();
    judge.sort_unstable();
    Some(json!({
        "answers": checked.len(),
        "attempts": attempts,
        "verified": count("verified"),
        "unverified": count("unverified"),
        "off": count("off"),
        "guarded": count("guarded"),
        "high_risk": checked.iter().filter(|v| v["high_risk"] == true).count(),
        "median_added_ms": median(&added),
        "p90_added_ms": p90(&added),
        "median_judge_ms": median(&judge),
        "p90_judge_ms": p90(&judge),
    }))
}

fn p90(sorted: &[u64]) -> Option<u64> {
    if sorted.is_empty() {
        None
    } else {
        Some(sorted[((sorted.len() * 9).div_ceil(10)).saturating_sub(1)])
    }
}

fn median(sorted: &[u64]) -> Option<u64> {
    if sorted.is_empty() {
        None
    } else {
        Some(sorted[sorted.len() / 2])
    }
}
