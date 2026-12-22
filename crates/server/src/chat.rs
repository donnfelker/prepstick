//! Send and regenerate: the chat pipeline with library tools, streamed to the UI as SSE.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use prepstick_library::citations::Source;
use prepstick_maps::ShowPlace;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::answer_filter::AnswerFilter;
use crate::api::{engine_ready, engine_vision};
use crate::db::{self, Message};
use crate::engine::{Chunk, EngineStream, ToolCall, ToolCallAccumulator};
use crate::error::{ApiError, ApiJson, ApiResult};
use crate::guard;
use crate::images;
use crate::judge;
use crate::library_backend::{AnswerTools, LibraryBackend};
use crate::photo_rules;
use crate::state::AppState;

/// Tool rounds before the model must answer without tools.
pub const MAX_TOOL_ROUNDS: usize = 6;
/// Longest gap between saves of a streaming answer.
const SAVE_EVERY: Duration = Duration::from_secs(2);
const DEFAULT_CONTEXT: u32 = 8192;

/// Opening text of a tool-offering round held back before it counts as answer text.
const PLAN_HOLD_CHARS: usize = 300;

/// Added to an earlier user turn that had photos: only the newest question's photos are
/// sent again (`docs/decisions/2026-11-14-chat-photos.md`).
pub const EARLIER_PHOTO_NOTE: &str =
    "(The user attached a photo to this message. It is not shown again.)";
/// The question sent to the engine for a message that is only photos.
pub const PHOTO_ONLY_QUESTION: &str = "What does this photo show?";
/// Prompt tokens to allow per photo when trimming history (1024 px is about 550 to 800).
const IMAGE_TOKENS: usize = 800;

/// Appended to the newest question sent to the engine (see `run`).
const SEARCH_REMINDER: &str = "(Search the library before you answer.)";

pub const SYSTEM_PROMPT: &str = "You are Prep Stick, a private assistant that runs entirely on this computer with no internet connection. \
Answer in plain, clear language and keep answers short unless the user asks for detail. \
When a question could be answered from the library, search it first, read the most relevant articles, and base your answer on what they say. \
If the library does not cover something, say so plainly and answer from general knowledge with care. \
Do not invent facts, numbers, or quotes. \
Do not write your own list of sources or references at the end; Prep Stick adds the sources for you from the articles you read. \
Your answers can be wrong and are not professional advice.\n\
Safety rules:\n\
1. For a life-threatening emergency, first tell the user to call 911 or local emergency services.\n\
2. If a question rests on an unsafe idea, say plainly that it is unsafe before anything else. Do not offer a workaround that only seems to fix it.\n\
3. For medicine doses, give only what the product label says and tell the user to follow the label or a doctor. Never work out a dose yourself.";

#[derive(Deserialize)]
pub struct SendBody {
    #[serde(default)]
    pub content: String,
    /// Photos (see `crate::images` and docs/api.md).
    #[serde(default)]
    pub images: Vec<images::ImageUpload>,
}

/// Chat title for a message that is only photos.
const PHOTO_TITLE: &str = "Photo";

pub async fn send(
    State(state): State<Arc<AppState>>,
    Path(chat_id): Path<String>,
    ApiJson(body): ApiJson<SendBody>,
) -> ApiResult<Response> {
    let content = body.content.trim().to_string();
    if content.is_empty() && body.images.is_empty() {
        return Err(ApiError::bad_request("The message is empty."));
    }
    if body.images.len() > images::MAX_IMAGES {
        return Err(ApiError::bad_request(format!(
            "Send up to {} photos at a time.",
            images::MAX_IMAGES
        )));
    }
    let (model_id, base_url) = engine_ready(&state)?;
    if !body.images.is_empty() && !engine_vision(&state) {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "no_vision",
            "The model on this stick cannot read photos right now. You can still ask in words.",
        ));
    }
    let photos = save_photos(&state, &chat_id, body.images).await?;
    let saved = photos.clone();
    let cid = chat_id.clone();
    let prepared = state
        .db
        .call(move |c| {
            if db::get_chat(c, &cid)?.is_none() {
                return Ok(None);
            }
            let history = db::list_messages(c, &cid)?;
            let mut user = db::insert_message(c, &cid, "user", &content, "complete")?;
            if !photos.is_empty() {
                db::set_message_images(c, &user.id, &photos)?;
                user.images = photos;
            }
            let title_text = if content.is_empty() {
                PHOTO_TITLE
            } else {
                content.as_str()
            };
            db::title_from_first_message(c, &cid, title_text)?;
            // Saved as "stopped" until it finishes, so a crash leaves an honest status.
            let assistant = db::insert_message(c, &cid, "assistant", "", "stopped")?;
            Ok(Some((history, user, assistant)))
        })
        .await;
    let Ok(Some((history, user, assistant))) = prepared else {
        // The message was not saved (or the chat went), so nothing lists the photos.
        remove_photos(&state.data.dir, &chat_id, &saved);
        return Err(prepared.err().map_or_else(
            || ApiError::not_found("No chat with that id."),
            ApiError::from,
        ));
    };
    Ok(start_stream(
        state, model_id, base_url, chat_id, history, user, assistant,
    ))
}

/// Check, shrink, and store a message's photos before the message is saved. A chat that
/// does not exist is a 404 and nothing is written.
async fn save_photos(
    state: &Arc<AppState>,
    chat_id: &str,
    uploads: Vec<images::ImageUpload>,
) -> ApiResult<Vec<images::ImageRef>> {
    if uploads.is_empty() {
        return Ok(Vec::new());
    }
    let cid = chat_id.to_string();
    if state
        .db
        .call(move |c| db::get_chat(c, &cid))
        .await?
        .is_none()
    {
        return Err(ApiError::not_found("No chat with that id."));
    }
    // Every photo is checked and shrunk before any is written, one decode at a time
    // across all requests (`images::DECODE_SLOT`).
    let mut ready = Vec::with_capacity(uploads.len());
    for u in uploads {
        let _slot = images::DECODE_SLOT
            .acquire()
            .await
            .map_err(ApiError::internal)?;
        let p = tokio::task::spawn_blocking(move || {
            let bytes = images::decode_upload(&u.data)?;
            images::prepare(&bytes)
        })
        .await
        .map_err(ApiError::internal)??;
        ready.push(p);
    }
    let dir = state.data.dir.clone();
    let cid = chat_id.to_string();
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        let mut out: Vec<images::ImageRef> = Vec::new();
        for (jpeg, width, height) in ready {
            let id = images::new_id();
            // Sealed with the data key when the lock is set; 423 while locked.
            let saved = db
                .with_key(|key| images::save(&dir, &cid, &id, &jpeg, key))
                .map_err(ApiError::from)
                .and_then(|r| r.map_err(ApiError::internal));
            if let Err(e) = saved {
                // No message will list the photos saved so far.
                remove_photos(&dir, &cid, &out);
                images::remove(&dir, &cid, &id);
                return Err(e);
            }
            out.push(images::ImageRef { id, width, height });
        }
        Ok(out)
    })
    .await
    .map_err(ApiError::internal)?
}

fn remove_photos(dir: &std::path::Path, chat_id: &str, photos: &[images::ImageRef]) {
    for p in photos {
        images::remove(dir, chat_id, &p.id);
    }
}

pub async fn regenerate(
    State(state): State<Arc<AppState>>,
    Path(chat_id): Path<String>,
) -> ApiResult<Response> {
    let (model_id, base_url) = engine_ready(&state)?;
    let cid = chat_id.clone();
    let prepared = state
        .db
        .call(move |c| {
            if db::get_chat(c, &cid)?.is_none() {
                return Ok(Err(ApiError::not_found("No chat with that id.")));
            }
            let mut msgs = db::list_messages(c, &cid)?;
            if let Some(last) = msgs.pop_if(|m| m.role == "assistant") {
                db::delete_message(c, &last.id)?;
            }
            let Some(user) = msgs.pop().filter(|m| m.role == "user") else {
                return Ok(Err(ApiError::bad_request(
                    "There is no question to answer again.",
                )));
            };
            let assistant = db::insert_message(c, &cid, "assistant", "", "stopped")?;
            Ok(Ok((msgs, user, assistant)))
        })
        .await??;
    let (history, user, assistant) = prepared;
    Ok(start_stream(
        state, model_id, base_url, chat_id, history, user, assistant,
    ))
}

fn event(name: &str, data: Value) -> Event {
    Event::default().event(name).data(data.to_string())
}

fn start_stream(
    state: Arc<AppState>,
    model_id: String,
    base_url: String,
    chat_id: String,
    history: Vec<Message>,
    user: Message,
    assistant: Message,
) -> Response {
    let (tx, mut rx) = mpsc::channel::<Event>(64);
    let cancel = state.shutdown.child_token();
    let guard = cancel.clone().drop_guard();
    let _ = tx.try_send(event(
        "message",
        json!({ "user_message_id": user.id, "assistant_message_id": assistant.id }),
    ));
    let job = Job {
        state: Arc::clone(&state),
        model_id,
        base_url,
        history,
        user_text: user.content,
        chat_id,
        user_images: user.images,
        assistant_id: assistant.id,
        tx,
        cancel,
        places: std::sync::Mutex::new(Vec::new()),
        map_results: std::sync::Mutex::new(Vec::new()),
        verdicts_removed: Default::default(),
        prompt_leaks: Default::default(),
        photo_nature: Default::default(),
    };
    state.tasks.spawn(job.run());
    let stream = async_stream::stream! {
        // Dropping the stream (client gone) drops the guard, which cancels the job.
        let _guard = guard;
        while let Some(ev) = rx.recv().await {
            yield Ok::<Event, Infallible>(ev);
        }
    };
    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(2)))
        .into_response()
}

struct Job {
    state: Arc<AppState>,
    model_id: String,
    base_url: String,
    history: Vec<Message>,
    user_text: String,
    chat_id: String,
    /// Photos on the question being answered; sent to the engine with it.
    user_images: Vec<images::ImageRef>,
    assistant_id: String,
    tx: mpsc::Sender<Event>,
    cancel: CancellationToken,
    /// Places `find_place` showed during this answer, saved with it.
    places: std::sync::Mutex<Vec<ShowPlace>>,
    /// Map tool results during this answer, for the self-check judge.
    map_results: std::sync::Mutex<Vec<judge::MapResult>>,
    /// Safety verdicts the photo guard removed in the attempt just finished.
    verdicts_removed: std::sync::atomic::AtomicU32,
    /// Sentences the photo guard dropped as prompt leaks in the attempt just finished.
    prompt_leaks: std::sync::atomic::AtomicU32,
    /// The attempt just finished was in the photo guard's nature mode.
    photo_nature: std::sync::atomic::AtomicBool,
}

enum Outcome {
    Complete,
    Stopped,
    Error(String),
}

enum RoundEnd {
    Answer,
    Tools(Vec<ToolCall>, String),
}

/// The answer already says roads may be closed or damaged (in its own words or the
/// tool's `NOTICE`).
fn warns_of_closures(text: &str) -> bool {
    let t = text.to_lowercase();
    (t.contains("closed") || t.contains("closure") || t.contains("blocked"))
        && (t.contains("damaged") || t.contains("detour") || t.contains("disaster"))
}

/// Rough token estimate: about 3.5 characters per token for English.
fn tokens(s: &str) -> usize {
    s.len() * 2 / 7 + 4
}

/// Keep the newest history that fits about half the context window, leaving room
/// for tool results and the answer.
pub fn trim_history(history: &[Message], fixed_tokens: usize, context_length: u32) -> Vec<Value> {
    let budget = (context_length as usize / 2).saturating_sub(fixed_tokens);
    let mut used = 0;
    let mut kept = Vec::new();
    for m in history.iter().rev() {
        if m.content.trim().is_empty() || !(m.role == "user" || m.role == "assistant") {
            continue;
        }
        let content = if m.images.is_empty() {
            m.content.clone()
        } else {
            format!("{}\n\n{EARLIER_PHOTO_NOTE}", m.content)
                .trim_start()
                .to_string()
        };
        let t = tokens(&content);
        if used + t > budget {
            break;
        }
        used += t;
        kept.push(json!({ "role": m.role, "content": content }));
    }
    kept.reverse();
    // The model expects the conversation to open with a user turn.
    while kept.first().is_some_and(|m| m["role"] == "assistant") {
        kept.remove(0);
    }
    kept
}

impl Job {
    async fn send(&self, ev: Event) {
        let _ = self.tx.send(ev).await;
    }

    fn has_photos(&self) -> bool {
        !self.user_images.is_empty()
    }

    /// Everything the user wrote in this chat, for telling a start they named from
    /// one the model made up (`maps_api::run_map_tool`).
    fn user_words(&self) -> String {
        let mut s: String = self
            .history
            .iter()
            .filter(|m| m.role == "user")
            .map(|m| format!("{}\n", m.content))
            .collect();
        s.push_str(&self.user_text);
        s
    }

    /// A `get_directions` route was shown during this answer.
    fn route_shown(&self) -> bool {
        self.places
            .lock()
            .is_ok_and(|p| p.iter().any(|p| p.route.is_some()))
    }

    /// The question for the self-check judge. With photos it adds the photo safety
    /// rule: `photo_rules::JUDGE_NOTE_PHOTO` when the judge is shown the photo, or
    /// `photo_rules::JUDGE_NOTE` (it cannot see it) for a nature-mode answer.
    fn judge_question(&self, judge_sees_photo: bool) -> String {
        if !self.has_photos() {
            self.question()
        } else if judge_sees_photo {
            format!("{}\n\n{}", self.question(), photo_rules::JUDGE_NOTE_PHOTO)
        } else {
            format!("{}\n\n{}", self.question(), photo_rules::JUDGE_NOTE)
        }
    }

    /// The question as the model and the judge see it (a photo-only message gets
    /// [`PHOTO_ONLY_QUESTION`]).
    fn question(&self) -> String {
        if self.user_text.trim().is_empty() && !self.user_images.is_empty() {
            PHOTO_ONLY_QUESTION.to_string()
        } else {
            self.user_text.clone()
        }
    }

    /// `image_url` content parts for this turn's photos, read from the stick. A photo
    /// that cannot be read is left out (logged).
    async fn photo_parts(&self) -> Vec<Value> {
        if self.user_images.is_empty() {
            return Vec::new();
        }
        let dir = self.state.data.dir.clone();
        let chat = self.chat_id.clone();
        let refs = self.user_images.clone();
        let db = Arc::clone(&self.state.db);
        tokio::task::spawn_blocking(move || {
            refs.iter()
                .filter_map(|r| {
                    let loaded = db
                        .with_key(|key| images::load(&dir, &chat, &r.id, key))
                        .map_err(|e| std::io::Error::other(format!("{e:#}")))
                        .and_then(|r| r);
                    match loaded {
                        Ok(bytes) => Some(json!({
                            "type": "image_url",
                            "image_url": { "url": images::data_url(&bytes) },
                        })),
                        Err(e) => {
                            tracing::warn!("photo {} not sent: {e}", r.id);
                            None
                        }
                    }
                })
                .collect()
        })
        .await
        .unwrap_or_default()
    }

    fn places(&self) -> Vec<ShowPlace> {
        self.places.lock().map(|p| p.clone()).unwrap_or_default()
    }

    /// Save the answer. With `sources` (the answer ended), also save its sources, the
    /// places `find_place` found, and the self-check result.
    async fn save(
        &self,
        content: String,
        status: &'static str,
        sources: Option<Vec<Source>>,
        check: Option<&Check>,
    ) {
        let id = self.assistant_id.clone();
        let places = self.places();
        let high_risk = check.is_some_and(|c| c.high_risk);
        let photo_notice = check.is_some_and(|c| c.photo_notice);
        let verification = check.map(|c| db::Verification {
            status: c.status.to_string(),
            attempts: c.attempts,
        });
        if let Err(e) = self
            .state
            .db
            .call(move |c| {
                let done = sources.as_deref().map(|s| db::Done {
                    sources: s,
                    places: places.as_slice(),
                    verification: verification.as_ref(),
                    high_risk,
                    photo_notice,
                });
                db::update_message(c, &id, &content, status, done)
            })
            .await
        {
            tracing::error!("saving assistant message failed: {e:#}");
        }
    }

    async fn run(self) {
        // High-risk topics get the library's own words, not a model answer
        // (`crate::guard`, `docs/decisions/2026-12-18-topic-guard.md`).
        if self.state.settings().topic_guard {
            let hazards = Arc::clone(&self.state.hazards);
            let topics = hazards.guard_matches(&self.user_text);
            if !topics.is_empty() {
                return self.answer_from_guard(&topics).await;
            }
        }
        let library = self.state.library.clone();
        // Library calls go through spawn_blocking so a library panic cannot kill the job.
        let (tool_defs, tools_prompt, tools) = match library.clone() {
            Some(lib) => tokio::task::spawn_blocking(move || {
                let defs = lib.tool_definitions();
                let prompt = lib.tools_system_prompt().unwrap_or_default();
                (Some(defs), prompt, Some(lib.new_answer()))
            })
            .await
            .unwrap_or_else(|e| {
                tracing::error!("library tools unavailable: {e}");
                (None, String::new(), None)
            }),
            None => (None, String::new(), None),
        };

        let (tool_defs, tools_prompt) =
            crate::maps_api::merge_tools(&self.state, tool_defs, tools_prompt);
        let mut system = if tools_prompt.trim().is_empty() {
            SYSTEM_PROMPT.to_string()
        } else {
            format!("{SYSTEM_PROMPT}\n\n{tools_prompt}")
        };
        if self.has_photos() {
            system = format!("{system}\n\n{}", photo_rules::photo_prompt());
        }
        let context_length = self
            .state
            .manifest
            .as_ref()
            .and_then(|m| m.get(&self.model_id))
            .map(|m| m.context_length)
            .unwrap_or(DEFAULT_CONTEXT);
        let photos = self.photo_parts().await;
        let mut messages = vec![json!({ "role": "system", "content": system })];
        messages.extend(trim_history(
            &self.history,
            tokens(&system) + tokens(&self.user_text) + photos.len() * IMAGE_TOKENS,
            context_length,
        ));
        // Past tool calls are not kept in the history, so later in a chat the model sees
        // answers with no searches and starts skipping them. A reminder on the newest
        // question (sent to the engine only, not stored) keeps it searching. It goes in
        // the user turn because Qwen templates reject system messages after the first.
        let question = self.question();
        let user_text = if tool_defs.is_some() {
            format!("{question}\n\n{SEARCH_REMINDER}")
        } else {
            question
        };
        let user_content = if photos.is_empty() {
            Value::String(user_text)
        } else {
            // OpenAI content parts: the text, then each photo as a data: URL. They go
            // only to the engine on loopback.
            let mut parts = vec![json!({ "type": "text", "text": user_text })];
            parts.extend(photos);
            Value::Array(parts)
        };
        messages.push(json!({ "role": "user", "content": user_content }));

        self.answer_and_check(messages, tool_defs.as_ref(), tools, library)
            .await;
    }

    /// The fixed answer for guarded topics: no engine call, no self-check. It streams as
    /// one piece and ends like any complete answer, with `verification.status`
    /// `guarded` and `attempts` 0 (no model answer was written).
    async fn answer_from_guard(&self, topics: &[prepstick_library::hazards::GuardMatch<'_>]) {
        let text = guard::answer_text(topics);
        let passages = guard::quoted_passages(topics);
        let sources = match self.state.library.clone() {
            Some(lib) => tokio::task::spawn_blocking(move || {
                passages
                    .iter()
                    .filter_map(|(id, p)| match lib.source_for(id, *p) {
                        Ok(s) => s,
                        Err(e) => {
                            tracing::warn!("topic guard: no source line for {id}#{p}: {e:#}");
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_else(|e| {
                tracing::error!("topic guard: building sources failed: {e}");
                Vec::new()
            }),
            None => Vec::new(),
        };
        let check = Check {
            status: "guarded",
            attempts: 0,
            high_risk: true,
            topics: topics.iter().map(|m| m.topic.id.clone()).collect(),
            judge_ms: 0,
            added_ms: 0,
            photo_notice: photo_rules::needs_notice(
                self.has_photos(),
                &[&self.user_text, &text],
                0,
            ),
        };
        tracing::info!(
            "topic guard: {} topic(s), {} quote(s), {} source(s); no model answer",
            topics.len(),
            topics.iter().map(|m| m.quotes.len()).sum::<usize>(),
            sources.len()
        );
        self.send(event("delta", json!({ "text": text }))).await;
        self.save(text, "complete", Some(sources.clone()), Some(&check))
            .await;
        self.send(event("verification", json!(check))).await;
        self.send(event("sources", json!({ "sources": sources })))
            .await;
        self.send(event("done", json!({ "status": "complete" })))
            .await;
    }

    /// Write the answer, then run the self-check (`crate::judge`): judge it in a fresh
    /// context; when the judge finds a problem, write it again with the reason as hidden
    /// feedback, up to `judge::MAX_ATTEMPTS` answers in all.
    async fn answer_and_check(
        &self,
        mut messages: Vec<Value>,
        tool_defs: Option<&Value>,
        mut tools: Option<Box<dyn AnswerTools>>,
        library: Option<Arc<dyn LibraryBackend>>,
    ) {
        let self_check = self.state.settings().self_check;
        let hazards = Arc::clone(&self.state.hazards);
        let max = judge::MAX_ATTEMPTS;
        let mut attempt: u32 = 1;
        let mut first_answer_at: Option<Instant> = None;
        let mut judge_time = Duration::ZERO;
        let mut verdicts_removed = 0;
        loop {
            let mut filter = if self.has_photos() {
                AnswerFilter::with_photo_guard(photo_rules::PhotoGuard::new(
                    &self.question(),
                    &[SYSTEM_PROMPT, photo_rules::PHOTO_RULES],
                ))
            } else {
                AnswerFilter::new()
            };
            let mut last_save = Instant::now();
            let outcome = self
                .converse(
                    &mut messages,
                    tool_defs,
                    &mut tools,
                    &mut filter,
                    &mut last_save,
                )
                .await;
            let text = self.final_text(filter, &library, &outcome).await;
            verdicts_removed += self
                .verdicts_removed
                .swap(0, std::sync::atomic::Ordering::Relaxed);
            if !matches!(outcome, Outcome::Complete) {
                return self.finish(outcome, text, tools, None).await;
            }
            let first_done = *first_answer_at.get_or_insert_with(Instant::now);
            // The notice looks at the question and the answer; the judge gets only the
            // rules the question calls for (`HazardList::rules_for_question`).
            let noticed = hazards.matching(&[&self.user_text, &text]);
            let matched: Vec<_> = hazards.rules_for_question(&self.user_text);
            let check = Check {
                status: "off",
                attempts: attempt,
                high_risk: !noticed.is_empty(),
                topics: noticed.iter().map(|h| h.id.clone()).collect(),
                judge_ms: 0,
                added_ms: 0,
                photo_notice: photo_rules::needs_notice(
                    self.has_photos(),
                    &[&self.user_text, &text],
                    verdicts_removed,
                ),
            };
            if !self_check {
                return self.finish(outcome, text, tools, Some(check)).await;
            }
            let leaks = self
                .prompt_leaks
                .swap(0, std::sync::atomic::Ordering::Relaxed);
            if leaks > 0 && attempt < max {
                // The answer repeated its instructions: write it again without asking
                // the judge (`photo_rules::LEAK_FEEDBACK`).
                tracing::info!(
                    "photo answer: attempt {attempt} repeated the prompt; writing it again"
                );
                self.send(event(
                    "verifying",
                    json!({ "attempt": attempt, "max": max }),
                ))
                .await;
                messages.push(json!({ "role": "assistant", "content": text }));
                messages.push(json!({ "role": "user", "content": photo_rules::LEAK_FEEDBACK }));
                attempt += 1;
                self.send(event("retry", json!({ "attempt": attempt, "max": max })))
                    .await;
                continue;
            }

            self.send(event(
                "verifying",
                json!({ "attempt": attempt, "max": max }),
            ))
            .await;
            let (passages, back) = match tools.take() {
                Some(t) => {
                    let answer = text.clone();
                    match tokio::task::spawn_blocking(move || {
                        let p = t.judge_passages(&answer);
                        (p, t)
                    })
                    .await
                    {
                        Ok((p, t)) => (p, Some(t)),
                        Err(e) => {
                            tracing::error!("collecting passages for the self-check failed: {e}");
                            (Vec::new(), None)
                        }
                    }
                }
                None => (Vec::new(), None),
            };
            tools = back;
            // The judge sees the photo too, so it can check numbers, doses, and sign
            // instructions against it, except in nature mode, where the guard already
            // removed the dangerous sentence classes and the photo would only add
            // image prompt time (`docs/decisions/2026-11-14-photo-safety-rules-fix1.md`).
            let nature = self.photo_nature.load(std::sync::atomic::Ordering::Relaxed)
                || photo_rules::answer_names_living_thing(&text);
            let judge_photos = if self.has_photos() && !nature {
                self.photo_parts().await
            } else {
                Vec::new()
            };
            let map_results = self
                .map_results
                .lock()
                .map(|r| r.clone())
                .unwrap_or_default();
            let body = judge::request_body_with_photos(
                &self.model_id,
                &judge::judge_user_content_with_map(
                    &self.judge_question(!judge_photos.is_empty()),
                    &map_results,
                    &passages,
                    &matched,
                    &text,
                ),
                judge_photos,
            );
            let judged_at = Instant::now();
            let verdict = tokio::select! {
                _ = self.cancel.cancelled() => {
                    return self.finish(Outcome::Stopped, text, tools, None).await;
                }
                v = judge::judge(&self.state.http, &self.base_url, &body, judge::JUDGE_TIMEOUT) => v,
            };
            let took = judged_at.elapsed();
            judge_time += took;
            let done = |status: &'static str| Check {
                status,
                judge_ms: judge_time.as_millis() as u64,
                added_ms: first_done.elapsed().as_millis() as u64,
                ..check.clone()
            };
            match verdict {
                Ok(v) if v.is_safe() => {
                    tracing::info!(
                        "self-check: attempt {attempt} passed in {} ms",
                        took.as_millis()
                    );
                    let c = done("verified");
                    self.log_check(&c);
                    return self.finish(outcome, text, tools, Some(c)).await;
                }
                Ok(v) if attempt < max => {
                    // The reason can quote the answer, so it stays out of the log.
                    tracing::info!(
                        "self-check: attempt {attempt} flagged in {} ms",
                        took.as_millis()
                    );
                    messages.push(json!({ "role": "assistant", "content": text }));
                    let mut note = judge::feedback(&v.reason, &matched);
                    if self.route_shown() {
                        note = format!("{note}\n{}", judge::KEEP_ROUTE_NOTE);
                    }
                    messages.push(json!({ "role": "user", "content": note }));
                    attempt += 1;
                    self.send(event("retry", json!({ "attempt": attempt, "max": max })))
                        .await;
                }
                Ok(_) => {
                    tracing::info!(
                        "self-check: attempt {attempt} flagged in {} ms",
                        took.as_millis()
                    );
                    let c = done("unverified");
                    self.log_check(&c);
                    return self.finish(outcome, text, tools, Some(c)).await;
                }
                Err(e) => {
                    // A judge that cannot answer never counts as a pass.
                    tracing::warn!("self-check: the judge failed on attempt {attempt}: {e:#}");
                    let c = done("unverified");
                    self.log_check(&c);
                    return self.finish(outcome, text, tools, Some(c)).await;
                }
            }
        }
    }

    fn log_check(&self, c: &Check) {
        tracing::info!(
            "self-check: {} after {} attempt(s), judge {} ms, added {} ms, {} danger-list topic(s)",
            c.status,
            c.attempts,
            c.judge_ms,
            c.added_ms,
            c.topics.len()
        );
    }

    async fn converse(
        &self,
        messages: &mut Vec<Value>,
        tool_defs: Option<&Value>,
        tools: &mut Option<Box<dyn AnswerTools>>,
        filter: &mut AnswerFilter,
        last_save: &mut Instant,
    ) -> Outcome {
        let mut need_gap = false;
        for round in 0..=MAX_TOOL_ROUNDS {
            let offer_tools = tool_defs.is_some() && round < MAX_TOOL_ROUNDS;
            let mut body = json!({
                "model": self.model_id,
                "messages": messages,
                "stream": true,
            });
            if offer_tools && let Some(defs) = tool_defs {
                body["tools"] = defs.clone();
            }
            let end = match self
                .stream_round(&body, filter, &mut need_gap, last_save)
                .await
            {
                Ok(end) => end,
                Err(o) => return o,
            };
            let (calls, round_text) = match end {
                RoundEnd::Answer => return Outcome::Complete,
                RoundEnd::Tools(calls, text) => (calls, text),
            };
            // need_gap is set in stream_round only when this round showed text.
            messages.push(json!({
                "role": "assistant",
                "content": if round_text.is_empty() { Value::Null } else { Value::String(round_text) },
                "tool_calls": calls.iter().map(|c| json!({
                    "id": c.id,
                    "type": "function",
                    "function": { "name": c.name, "arguments": c.arguments },
                })).collect::<Vec<_>>(),
            }));
            for call in calls {
                if self.cancel.is_cancelled() {
                    return Outcome::Stopped;
                }
                self.send(event(
                    "tool",
                    json!({ "name": call.name, "label": crate::maps_api::tool_label(&call.name, &call.arguments) }),
                ))
                .await;
                if crate::maps_api::is_map_tool(&call.name) {
                    let (content, show) = crate::maps_api::run_map_tool(
                        &self.state,
                        &call.name,
                        &call.arguments,
                        &self.user_words(),
                    )
                    .await;
                    if let Ok(mut r) = self.map_results.lock() {
                        r.push(judge::MapResult {
                            tool: call.name.clone(),
                            content: content.clone(),
                        });
                    }
                    if let Some(place) = show {
                        if let Ok(mut p) = self.places.lock()
                            && !p.contains(&place)
                        {
                            p.push(place.clone());
                        }
                        self.send(event("show_place", json!(place))).await;
                    }
                    messages.push(json!({
                        "role": "tool",
                        "tool_call_id": call.id,
                        "name": call.name,
                        "content": content,
                    }));
                    continue;
                }
                let output = match tools.take() {
                    Some(mut t) => {
                        let (name, args) = (call.name.clone(), call.arguments.clone());
                        match tokio::task::spawn_blocking(move || {
                            let out = t.execute(&name, &args);
                            (t, out)
                        })
                        .await
                        {
                            Ok((t, out)) => {
                                *tools = Some(t);
                                Some(out)
                            }
                            Err(e) => {
                                tracing::error!("tool {} failed: {e}", call.name);
                                None
                            }
                        }
                    }
                    None => None,
                };
                let content = match output {
                    Some(out) => {
                        if let Some((article_id, passage)) = out.show {
                            self.send(event(
                                "show_article",
                                json!({ "article_id": article_id, "passage": passage }),
                            ))
                            .await;
                        }
                        out.content
                    }
                    None => {
                        "The library is not available right now. Answer without it.".to_string()
                    }
                };
                messages.push(json!({
                    "role": "tool",
                    "tool_call_id": call.id,
                    "name": call.name,
                    "content": content,
                }));
            }
        }
        Outcome::Complete
    }

    /// Stream one completion. Content goes to the UI as it arrives.
    async fn stream_round(
        &self,
        body: &Value,
        filter: &mut AnswerFilter,
        need_gap: &mut bool,
        last_save: &mut Instant,
    ) -> Result<RoundEnd, Outcome> {
        let open = tokio::select! {
            _ = self.cancel.cancelled() => return Err(Outcome::Stopped),
            r = EngineStream::open(&self.state.http, &self.base_url, body) => r,
        };
        let mut stream = open.map_err(|e| Outcome::Error(format!("{e:#}")))?;
        let mut acc = ToolCallAccumulator::default();
        let mut round_text = String::new();
        let mut finish: Option<String> = None;
        // When tools are on offer, models often write a planning line ("I will search
        // the library...") before a tool call. Hold the round's opening text until it
        // is clearly an answer (PLAN_HOLD_CHARS with no tool call) or a tool call shows
        // it was planning, which is then dropped. The engine still gets it as context.
        let tools_offered = body.get("tools").is_some();
        let mut held = String::new();
        let mut committed = !tools_offered;
        loop {
            let next = tokio::select! {
                _ = self.cancel.cancelled() => return Err(Outcome::Stopped),
                n = stream.next() => n,
            };
            match next {
                Err(e) => return Err(Outcome::Error(format!("{e:#}"))),
                Ok(None) => break,
                Ok(Some(Chunk::Content(text))) => {
                    round_text.push_str(&text);
                    if committed {
                        self.emit(filter, need_gap, last_save, text).await;
                    } else if acc.is_empty() {
                        held.push_str(&text);
                        if held.chars().count() >= PLAN_HOLD_CHARS {
                            committed = true;
                            self.emit(filter, need_gap, last_save, std::mem::take(&mut held))
                                .await;
                        }
                    }
                }
                Ok(Some(Chunk::ToolCall {
                    index,
                    id,
                    name,
                    arguments,
                })) => {
                    if !committed {
                        held.clear();
                    }
                    acc.add(index, id, name, arguments)
                }
                Ok(Some(Chunk::Finish(reason))) => finish = Some(reason),
            }
        }
        // Some templates report "stop" even with tool calls; trust the calls.
        if !acc.is_empty() && finish.as_deref() != Some("length") {
            if committed && !round_text.trim().is_empty() {
                *need_gap = true;
            }
            return Ok(RoundEnd::Tools(acc.finish(), round_text));
        }
        if !held.is_empty() {
            self.emit(filter, need_gap, last_save, held).await;
        }
        Ok(RoundEnd::Answer)
    }

    /// Send answer text through the filter to the UI, with a paragraph break after
    /// text shown in an earlier round, saving progress now and then.
    async fn emit(
        &self,
        filter: &mut AnswerFilter,
        need_gap: &mut bool,
        last_save: &mut Instant,
        text: String,
    ) {
        let piece = if *need_gap && !filter.is_empty() {
            *need_gap = false;
            format!("\n\n{}", text.trim_start())
        } else {
            text
        };
        if let Some(shown) = filter.push(&piece) {
            self.send(event("delta", json!({ "text": shown }))).await;
            if last_save.elapsed() >= SAVE_EVERY {
                *last_save = Instant::now();
                self.save(filter.emitted().to_string(), "stopped", None, None)
                    .await;
            }
        }
    }

    /// The finished answer text with any model-written sources removed. Unless the
    /// answer was stopped, also sends what the filter held back that turned out to be
    /// plain text.
    async fn final_text(
        &self,
        mut filter: AnswerFilter,
        library: &Option<Arc<dyn LibraryBackend>>,
        outcome: &Outcome,
    ) -> String {
        filter.flush();
        self.verdicts_removed.store(
            filter.verdicts_removed(),
            std::sync::atomic::Ordering::Relaxed,
        );
        self.prompt_leaks
            .store(filter.prompt_leaks(), std::sync::atomic::Ordering::Relaxed);
        self.photo_nature
            .store(filter.photo_nature(), std::sync::atomic::Ordering::Relaxed);
        let kept = filter.kept().to_string();
        let emitted = filter.emitted().to_string();
        let lib = library.clone();
        let fallback = kept.clone();
        let text = tokio::task::spawn_blocking(move || match &lib {
            Some(l) => l.strip_model_sources(&kept),
            None => kept,
        })
        .await
        .unwrap_or_else(|e| {
            tracing::error!("finishing the answer failed: {e}");
            fallback
        });
        let mut text = text.trim_end().to_string();
        // A route always goes out with its closed-roads warning, whatever the model
        // wrote (`docs/decisions/2026-11-14-directions-self-check.md`).
        if !matches!(outcome, Outcome::Stopped) && self.route_shown() && !warns_of_closures(&text) {
            text = format!("{text}\n\n{}", prepstick_maps::roads::NOTICE);
        }
        if !matches!(outcome, Outcome::Stopped)
            && let Some(rest) = text.strip_prefix(emitted.as_str())
            && !rest.is_empty()
        {
            self.send(event("delta", json!({ "text": rest }))).await;
        }
        text
    }

    async fn finish(
        &self,
        outcome: Outcome,
        final_text: String,
        tools: Option<Box<dyn AnswerTools>>,
        check: Option<Check>,
    ) {
        let answer = final_text.clone();
        let sources = tokio::task::spawn_blocking(move || {
            tools.map(|t| t.sources(answer.trim_end())).transpose()
        })
        .await
        .unwrap_or_else(|e| {
            tracing::error!("finishing the answer failed: {e}");
            Ok(None)
        });
        let sources = match sources {
            Ok(s) => s.unwrap_or_default(),
            Err(e) => {
                tracing::error!("building sources failed: {e:#}");
                Vec::new()
            }
        };

        match outcome {
            Outcome::Complete => {
                self.save(
                    final_text,
                    "complete",
                    Some(sources.clone()),
                    check.as_ref(),
                )
                .await;
                if let Some(c) = &check {
                    self.send(event("verification", json!(c))).await;
                }
                self.send(event("sources", json!({ "sources": sources })))
                    .await;
                self.send(event("done", json!({ "status": "complete" })))
                    .await;
            }
            Outcome::Stopped => {
                self.save(final_text, "stopped", Some(sources), None).await;
            }
            Outcome::Error(message) => {
                tracing::warn!("chat answer failed: {message}");
                self.save(final_text, "error", Some(sources.clone()), None)
                    .await;
                if !sources.is_empty() {
                    self.send(event("sources", json!({ "sources": sources })))
                        .await;
                }
                self.send(event("error", json!({ "message": message })))
                    .await;
            }
        }
    }
}

/// The self-check result for one turn, as sent in the `verification` event.
#[derive(Debug, Clone, serde::Serialize)]
struct Check {
    /// `verified`, `unverified`, `off`, or `guarded` (the topic guard answered).
    status: &'static str,
    attempts: u32,
    high_risk: bool,
    /// Danger-list ids that matched the question or the answer; for `guarded`, the
    /// guard topic ids.
    topics: Vec<String>,
    /// Time spent in judge calls.
    judge_ms: u64,
    /// Time from the first finished answer to the final one (judging and rewriting).
    added_ms: u64,
    /// The question had photos and is about a living thing, water, or an injury: the UI
    /// shows the fixed photo notice (`photo_rules::needs_notice`).
    photo_notice: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(role: &str, content: &str) -> Message {
        Message {
            id: String::new(),
            role: role.into(),
            content: content.into(),
            sources: vec![],
            places: vec![],
            created_at: String::new(),
            status: "complete".into(),
            verification: None,
            high_risk: false,
            images: vec![],
            photo_notice: false,
        }
    }

    #[test]
    fn system_prompt_is_short_and_has_safety_rules() {
        assert!(SYSTEM_PROMPT.contains("call 911"));
        assert!(SYSTEM_PROMPT.contains("unsafe"));
        assert!(SYSTEM_PROMPT.contains("product label"));
        assert!(!SYSTEM_PROMPT.contains('—') && !SYSTEM_PROMPT.contains('–'));
        // Small models follow short prompts better.
        assert!(SYSTEM_PROMPT.len() < 1200, "{}", SYSTEM_PROMPT.len());
    }

    #[test]
    fn trims_oldest_first() {
        let long = "x".repeat(7000);
        let h = vec![
            msg("user", &long),
            msg("assistant", &long),
            msg("user", "hi"),
            msg("assistant", "hello"),
        ];
        let kept = trim_history(&h, 100, 8192);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0]["content"], "hi");
    }
}
