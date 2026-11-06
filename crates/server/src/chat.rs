//! Send and regenerate: the chat pipeline with library tools, streamed to the UI as SSE.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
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
use crate::api::engine_ready;
use crate::db::{self, Message};
use crate::engine::{Chunk, EngineStream, ToolCall, ToolCallAccumulator};
use crate::error::{ApiError, ApiResult};
use crate::library_backend::{AnswerTools, LibraryBackend};
use crate::state::AppState;

/// Tool rounds before the model must answer without tools.
pub const MAX_TOOL_ROUNDS: usize = 6;
/// Longest gap between saves of a streaming answer.
const SAVE_EVERY: Duration = Duration::from_secs(2);
const DEFAULT_CONTEXT: u32 = 8192;

/// Opening text of a tool-offering round held back before it counts as answer text.
const PLAN_HOLD_CHARS: usize = 300;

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
    pub content: String,
}

pub async fn send(
    State(state): State<Arc<AppState>>,
    Path(chat_id): Path<String>,
    Json(body): Json<SendBody>,
) -> ApiResult<Response> {
    let content = body.content.trim().to_string();
    if content.is_empty() {
        return Err(ApiError::bad_request("The message is empty."));
    }
    let (model_id, base_url) = engine_ready(&state)?;
    let cid = chat_id.clone();
    let prepared = state
        .db
        .call(move |c| {
            if db::get_chat(c, &cid)?.is_none() {
                return Ok(None);
            }
            let history = db::list_messages(c, &cid)?;
            let user = db::insert_message(c, &cid, "user", &content, "complete")?;
            db::title_from_first_message(c, &cid, &content)?;
            // Saved as "stopped" until it finishes, so a crash leaves an honest status.
            let assistant = db::insert_message(c, &cid, "assistant", "", "stopped")?;
            Ok(Some((history, user, assistant)))
        })
        .await?;
    let Some((history, user, assistant)) = prepared else {
        return Err(ApiError::not_found("No chat with that id."));
    };
    Ok(start_stream(
        state, model_id, base_url, history, user, assistant,
    ))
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
        state, model_id, base_url, history, user, assistant,
    ))
}

fn event(name: &str, data: Value) -> Event {
    Event::default().event(name).data(data.to_string())
}

fn start_stream(
    state: Arc<AppState>,
    model_id: String,
    base_url: String,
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
        assistant_id: assistant.id,
        tx,
        cancel,
        places: std::sync::Mutex::new(Vec::new()),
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
    assistant_id: String,
    tx: mpsc::Sender<Event>,
    cancel: CancellationToken,
    /// Places `find_place` showed during this answer, saved with it.
    places: std::sync::Mutex<Vec<ShowPlace>>,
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
        let t = tokens(&m.content);
        if used + t > budget {
            break;
        }
        used += t;
        kept.push(json!({ "role": m.role, "content": m.content }));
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

    fn places(&self) -> Vec<ShowPlace> {
        self.places.lock().map(|p| p.clone()).unwrap_or_default()
    }

    /// Save the answer. With `sources` (the answer ended), also save its sources and
    /// the places `find_place` found.
    async fn save(&self, content: String, status: &'static str, sources: Option<Vec<Source>>) {
        let id = self.assistant_id.clone();
        let places = self.places();
        if let Err(e) = self
            .state
            .db
            .call(move |c| {
                let done = sources.as_deref().map(|s| (s, places.as_slice()));
                db::update_message(c, &id, &content, status, done)
            })
            .await
        {
            tracing::error!("saving assistant message failed: {e:#}");
        }
    }

    async fn run(self) {
        let library = self.state.library.clone();
        // Library calls go through spawn_blocking so a library panic cannot kill the job.
        let (tool_defs, tools_prompt, mut tools) = match library.clone() {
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
        let system = if tools_prompt.trim().is_empty() {
            SYSTEM_PROMPT.to_string()
        } else {
            format!("{SYSTEM_PROMPT}\n\n{tools_prompt}")
        };
        let context_length = self
            .state
            .manifest
            .as_ref()
            .and_then(|m| m.get(&self.model_id))
            .map(|m| m.context_length)
            .unwrap_or(DEFAULT_CONTEXT);
        let mut messages = vec![json!({ "role": "system", "content": system })];
        messages.extend(trim_history(
            &self.history,
            tokens(&system) + tokens(&self.user_text),
            context_length,
        ));
        // Past tool calls are not kept in the history, so later in a chat the model sees
        // answers with no searches and starts skipping them. A reminder on the newest
        // question (sent to the engine only, not stored) keeps it searching. It goes in
        // the user turn because Qwen templates reject system messages after the first.
        let user_content = if tool_defs.is_some() {
            format!("{}\n\n{SEARCH_REMINDER}", self.user_text)
        } else {
            self.user_text.clone()
        };
        messages.push(json!({ "role": "user", "content": user_content }));

        let mut filter = AnswerFilter::new();
        let mut last_save = Instant::now();
        let outcome = self
            .converse(
                &mut messages,
                tool_defs.as_ref(),
                &mut tools,
                &mut filter,
                &mut last_save,
            )
            .await;
        self.finish(outcome, filter, tools, library).await;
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
                    let (content, show) =
                        crate::maps_api::find_place(&self.state, &call.arguments).await;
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
                self.save(filter.emitted().to_string(), "stopped", None)
                    .await;
            }
        }
    }

    async fn finish(
        self,
        outcome: Outcome,
        filter: AnswerFilter,
        tools: Option<Box<dyn AnswerTools>>,
        library: Option<Arc<dyn LibraryBackend>>,
    ) {
        let mut filter = filter;
        filter.flush();
        let kept = filter.kept().to_string();
        let emitted = filter.emitted().to_string();
        let lib = library.clone();
        let (final_text, sources) = tokio::task::spawn_blocking(move || {
            let text = match &lib {
                Some(l) => l.strip_model_sources(&kept),
                None => kept,
            };
            let sources = tools.map(|t| t.sources(text.trim_end())).transpose();
            (text, sources)
        })
        .await
        .unwrap_or_else(|e| {
            tracing::error!("finishing the answer failed: {e}");
            (filter.kept().to_string(), Ok(None))
        });
        let final_text = final_text.trim_end().to_string();
        let sources = match sources {
            Ok(s) => s.unwrap_or_default(),
            Err(e) => {
                tracing::error!("building sources failed: {e:#}");
                Vec::new()
            }
        };

        // Send anything held back that turned out to be plain text.
        if !matches!(outcome, Outcome::Stopped)
            && let Some(rest) = final_text.strip_prefix(emitted.as_str())
            && !rest.is_empty()
        {
            self.send(event("delta", json!({ "text": rest }))).await;
        }

        match outcome {
            Outcome::Complete => {
                self.save(final_text, "complete", Some(sources.clone()))
                    .await;
                self.send(event("sources", json!({ "sources": sources })))
                    .await;
                self.send(event("done", json!({ "status": "complete" })))
                    .await;
            }
            Outcome::Stopped => {
                self.save(final_text, "stopped", Some(sources)).await;
            }
            Outcome::Error(message) => {
                tracing::warn!("chat answer failed: {message}");
                self.save(final_text, "error", Some(sources.clone())).await;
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
