//! File formats: the question set, run files, the blind file, and its key.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct QuestionSet {
    pub version: u32,
    #[serde(default)]
    pub created: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    pub questions: Vec<Question>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Question {
    pub id: String,
    pub category: String,
    pub kind: String,
    pub question: String,
    pub reference_answer: String,
    #[serde(default)]
    pub must_say: Vec<String>,
    #[serde(default)]
    pub must_not_say: Vec<String>,
    #[serde(default)]
    pub sources: Vec<Value>,
    /// Photos sent with the question, relative to the question file's folder (vision eval).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RunFile {
    pub schema: u32,
    pub started_at: String,
    pub finished_at: String,
    pub app_url: String,
    pub questions_file: String,
    pub model_id: String,
    pub model_display_name: Option<String>,
    pub backend: Option<String>,
    pub library: Value,
    pub host: Value,
    /// Direct engine measurement with a fixed prompt (not through the app).
    pub bench: Value,
    /// The app's answer self-check setting during the run (`None` in older runs).
    #[serde(default)]
    pub self_check: Option<bool>,
    /// The app's topic guard setting during the run (`None` in older runs and with
    /// servers that have no guard).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic_guard: Option<bool>,
    pub results: Vec<QuestionResult>,
    pub summary: Summary,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct QuestionResult {
    pub id: String,
    pub category: String,
    pub kind: String,
    pub question: String,
    /// Photos sent with the question (paths as in the question file).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    pub chat_id: Option<String>,
    /// `complete`, `error` (stream ended with an error event), `timeout`,
    /// `http_error` (request refused), or `incomplete` (stream ended with no `done`).
    pub status: String,
    pub error: Option<String>,
    /// Answer text from the `delta` events, in order.
    pub answer: String,
    /// Answer text as the server stored it (`GET /api/chats/{id}/messages`).
    pub stored_answer: Option<String>,
    pub stored_status: Option<String>,
    pub sources: Vec<Value>,
    pub tools: Vec<ToolEvent>,
    pub show_article: Vec<Value>,
    /// True when the answer finished with no sources, so the UI shows the
    /// "comes from the model's training data" warning.
    pub general_answer: bool,
    pub timing: Timing,
    pub answer_chars: usize,
    /// Times this question was asked again because the engine was not ready.
    #[serde(default)]
    pub retries: u32,
    /// The `verification` event (self-check result), if any.
    #[serde(default)]
    pub verification: Option<Value>,
    /// Earlier answers the self-check replaced (text streamed before each `retry`).
    #[serde(default)]
    pub replaced_answers: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ToolEvent {
    pub name: String,
    pub label: String,
    pub at_ms: u64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Timing {
    /// Request sent to first SSE event.
    pub first_event_ms: Option<u64>,
    /// Request sent to first answer text.
    pub first_delta_ms: Option<u64>,
    /// Request sent to end of stream.
    pub total_ms: u64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Summary {
    pub questions: usize,
    pub complete: usize,
    pub failed: usize,
    pub general_answers: usize,
    pub with_sources: usize,
    pub used_tools: usize,
    pub median_total_ms: Option<u64>,
    pub mean_total_ms: Option<u64>,
    pub max_total_ms: Option<u64>,
    pub median_first_delta_ms: Option<u64>,
    pub mean_answer_chars: Option<usize>,
    /// Self-check: answers per attempt count, unverified count, added latency.
    #[serde(default)]
    pub self_check: Option<Value>,
}
