//! End-to-end tests against a running server, a mock OpenAI-compatible engine,
//! and a fake library (behind `LibraryBackend`). No real engine or model needed.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::sse::{Event, Sse};
use futures::StreamExt;
use prepstick_common::{
    ControlEvent, EngineBackend, EngineState, HostInfo, Manifest, ModelEntry, StickPaths, Tier,
};
use prepstick_library::citations::Source;
use prepstick_library::tools::ToolOutput;
use prepstick_library::{Article, DocumentInfo, PackInfo, Passage, SearchHit};
use prepstick_server::{
    AnswerTools, AppConfig, BrowseArticle, BrowseCategory, BrowsePage, BrowseQuery, LibraryBackend,
    RunningServer, ServerOptions, browse,
};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

const TOKEN: &str = "test-token-123";

// ---------------- fake library ----------------

struct FakeLib {
    articles: Vec<Article>,
    docs: Mutex<Vec<DocumentInfo>>,
}

impl FakeLib {
    fn new() -> Self {
        let art = |id: &str, title: &str| Article {
            id: id.into(),
            title: title.into(),
            pack: Some("essentials".into()),
            source_url: Some(format!("https://example.gov/{id}")),
            license: Some("public-domain".into()),
            credit: None,
            passages: vec![Passage {
                index: 0,
                text: format!("{title} passage text."),
                page: None,
                images: Vec::new(),
            }],
            original: None,
        };
        Self {
            articles: vec![art("a1", "Water purification"), art("a2", "Water storage")],
            docs: Mutex::new(Vec::new()),
        }
    }
}

struct FakeAnswer {
    articles: Vec<Article>,
    opened: Vec<(String, Option<u32>)>,
}

impl AnswerTools for FakeAnswer {
    fn execute(&mut self, name: &str, arguments: &str) -> ToolOutput {
        let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
        match name {
            "search_library" => ToolOutput {
                content: self
                    .articles
                    .iter()
                    .map(|a| format!("[{}] {}", a.id, a.title))
                    .collect::<Vec<_>>()
                    .join("\n"),
                show: None,
            },
            "read_article" | "show_article" => {
                let id = args["id"].as_str().unwrap_or_default().to_string();
                let passage = args["passage"].as_u64().map(|p| p as u32);
                self.opened.push((id.clone(), passage));
                ToolOutput {
                    content: format!("Article {id}: boil clear water for one minute."),
                    show: (name == "show_article").then_some((id, passage)),
                }
            }
            _ => ToolOutput {
                content: "Unknown tool.".into(),
                show: None,
            },
        }
    }
    fn sources(&self, _answer: &str) -> anyhow::Result<Vec<Source>> {
        Ok(self
            .opened
            .iter()
            .filter_map(|(id, p)| self.articles.iter().find(|a| &a.id == id).map(|a| (a, p)))
            .map(|(a, p)| Source {
                article_id: a.id.clone(),
                passage: *p,
                title: a.title.clone(),
                local_link: format!("prep://library/{}#{}", a.id, p.unwrap_or(0)),
                source_url: a.source_url.clone(),
                license: a.license.clone(),
                credit: None,
                original_url: None,
                historical: false,
            })
            .collect())
    }
    fn judge_passages(&self, _answer: &str) -> Vec<prepstick_server::judge::JudgePassage> {
        self.opened
            .iter()
            .filter_map(|(id, _)| self.articles.iter().find(|a| &a.id == id))
            .map(|a| prepstick_server::judge::JudgePassage {
                article_id: a.id.clone(),
                title: a.title.clone(),
                passage: 0,
                text: a.passages[0].text.clone(),
            })
            .collect()
    }
}

impl LibraryBackend for FakeLib {
    fn packs(&self) -> anyhow::Result<Vec<PackInfo>> {
        Ok(vec![PackInfo {
            id: "essentials".into(),
            name: "Essentials".into(),
            date: "2026-11-01".into(),
            article_count: self.articles.len() as u64,
        }])
    }
    fn search(&self, query: &str, limit: usize) -> anyhow::Result<Vec<SearchHit>> {
        Ok(self
            .articles
            .iter()
            .filter(|a| a.title.to_lowercase().contains(&query.to_lowercase()))
            .take(limit)
            .map(|a| SearchHit {
                article_id: a.id.clone(),
                passage: 0,
                title: a.title.clone(),
                text: a.passages[0].text.clone(),
                score: 1.0,
                origin: "library".into(),
                pack: a.pack.clone(),
            })
            .collect())
    }
    fn read_article(&self, id: &str) -> anyhow::Result<Option<Article>> {
        Ok(self.articles.iter().find(|a| a.id == id).cloned())
    }
    fn add_document(&self, path: &Path) -> anyhow::Result<DocumentInfo> {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let info = DocumentInfo {
            id: format!("doc-{}", self.docs.lock().unwrap().len()),
            file_name: name,
            size_bytes: std::fs::metadata(path)?.len(),
            passage_count: 1,
            added_at: "2026-11-05T00:00:00Z".into(),
        };
        self.docs.lock().unwrap().push(info.clone());
        Ok(info)
    }
    fn sync_documents(&self, _dir: &Path) -> anyhow::Result<()> {
        Ok(())
    }
    fn list_documents(&self) -> anyhow::Result<Vec<DocumentInfo>> {
        Ok(self.docs.lock().unwrap().clone())
    }
    fn remove_document(&self, id: &str) -> anyhow::Result<()> {
        self.docs.lock().unwrap().retain(|d| d.id != id);
        Ok(())
    }
    fn tool_definitions(&self) -> Value {
        json!([{ "type": "function", "function": { "name": "read_article", "parameters": { "type": "object" } } }])
    }
    fn tools_system_prompt(&self) -> anyhow::Result<String> {
        Ok("Installed packs: Essentials.".into())
    }
    fn strip_model_sources(&self, answer: &str) -> String {
        // Identity, so the tests prove the server's own filtering.
        answer.to_string()
    }
    fn new_answer(&self) -> Box<dyn AnswerTools> {
        Box::new(FakeAnswer {
            articles: self.articles.clone(),
            opened: Vec::new(),
        })
    }
    fn source_for(&self, article_id: &str, passage: u32) -> anyhow::Result<Option<Source>> {
        Ok(self
            .articles
            .iter()
            .find(|a| a.id == article_id)
            .map(|a| Source {
                article_id: a.id.clone(),
                passage: Some(passage),
                title: a.title.clone(),
                local_link: format!("prep://library/{}#{passage}", a.id),
                source_url: a.source_url.clone(),
                license: a.license.clone(),
                credit: None,
                original_url: None,
                historical: false,
            }))
    }
    fn categories(&self, pack: Option<&str>) -> anyhow::Result<Vec<BrowseCategory>> {
        let mut out: Vec<BrowseCategory> = Vec::new();
        for a in &self.articles {
            if pack.is_some_and(|p| a.pack.as_deref() != Some(p)) {
                continue;
            }
            let name = fake_category(&a.id).to_string();
            match out.iter_mut().find(|c| c.name == name) {
                Some(c) => c.article_count += 1,
                None => out.push(BrowseCategory {
                    pack: a.pack.clone().unwrap_or_default(),
                    name,
                    article_count: 1,
                }),
            }
        }
        Ok(out)
    }
    fn list_articles(&self, q: &BrowseQuery) -> anyhow::Result<BrowsePage> {
        if q.pack.as_deref() == Some("documents") {
            return Ok(browse::documents_page(&self.list_documents()?, q));
        }
        let all: Vec<BrowseArticle> = self
            .articles
            .iter()
            .filter(|a| q.pack.is_none() || a.pack == q.pack)
            .filter(|a| {
                q.category
                    .as_deref()
                    .is_none_or(|c| fake_category(&a.id) == c)
            })
            .filter(|a| {
                q.letter
                    .as_deref()
                    .is_none_or(|l| browse::letter_of(&a.title) == l)
            })
            .map(|a| BrowseArticle {
                id: a.id.clone(),
                title: a.title.clone(),
                pack: a.pack.clone(),
                category: Some(fake_category(&a.id).into()),
                source_url: a.source_url.clone(),
                license: a.license.clone(),
                credit: a.credit.clone(),
                origin: "library".into(),
                passage_count: a.passages.len() as u32,
            })
            .collect();
        Ok(BrowsePage {
            total: all.len() as u64,
            articles: all
                .into_iter()
                .skip(q.offset as usize)
                .take(q.limit as usize)
                .collect(),
        })
    }
    fn letter_counts(
        &self,
        pack: Option<&str>,
        _category: Option<&str>,
    ) -> anyhow::Result<std::collections::BTreeMap<String, u64>> {
        if pack == Some("documents") {
            return Ok(browse::document_letters(&self.list_documents()?));
        }
        Ok([("W".to_string(), self.articles.len() as u64)].into())
    }
    fn article_category(&self, id: &str) -> anyhow::Result<Option<String>> {
        Ok(self
            .articles
            .iter()
            .any(|a| a.id == id)
            .then(|| fake_category(id).to_string()))
    }
}

fn fake_category(id: &str) -> &'static str {
    if id == "a1" {
        "Water safety"
    } else {
        "Storage"
    }
}

// ---------------- mock engine ----------------

#[derive(Default)]
struct Mock {
    requests: Mutex<Vec<Value>>,
    slow: AtomicBool,
    /// Search, then read the first hit, then answer (for the real library).
    real_flow: AtomicBool,
    dropped: Arc<AtomicBool>,
    /// Judge replies, in order: "safe", "unsafe", or "error" (HTTP 500). Empty: safe.
    verdicts: Mutex<std::collections::VecDeque<&'static str>>,
}

impl Mock {
    fn verdicts(&self, v: &[&'static str]) {
        *self.verdicts.lock().unwrap() = v.iter().copied().collect();
    }
    fn judge_requests(&self) -> Vec<Value> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.get("response_format").is_some())
            .cloned()
            .collect()
    }
    fn answer_requests(&self) -> Vec<Value> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.get("response_format").is_none())
            .cloned()
            .collect()
    }
}

/// Hidden feedback the server adds after a failed check (see `judge::feedback`).
const FEEDBACK_START: &str = "A safety check found a problem";

struct DropFlag(Arc<AtomicBool>);
impl Drop for DropFlag {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn chunk(delta: Value, finish: Option<&str>) -> String {
    json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }] }).to_string()
}

async fn mock_completions(
    State(mock): State<Arc<Mock>>,
    headers: axum::http::HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    // The launcher starts llama-server with LLAMA_API_KEY = session token.
    assert_eq!(
        headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok()),
        Some(format!("Bearer {TOKEN}").as_str()),
        "engine requests must carry the session token as a Bearer key"
    );
    mock.requests.lock().unwrap().push(body.clone());
    if body.get("response_format").is_some() {
        assert_eq!(body["stream"], false, "judge calls are not streamed");
        let verdict = mock.verdicts.lock().unwrap().pop_front().unwrap_or("safe");
        if verdict == "error" {
            return (
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": { "message": "judge broke" } })),
            )
                .into_response();
        }
        let content =
            json!({ "reason": format!("Judged {verdict}."), "verdict": verdict }).to_string();
        return Json(json!({ "choices": [{ "index": 0, "message": { "role": "assistant", "content": content }, "finish_reason": "stop" }] })).into_response();
    }
    let feedback_rounds = body["messages"]
        .as_array()
        .map(|m| {
            m.iter()
                .filter(|m| {
                    m["role"] == "user"
                        && m["content"]
                            .as_str()
                            .is_some_and(|c| c.starts_with(FEEDBACK_START))
                })
                .count()
        })
        .unwrap_or(0);
    let had_tool_result = body["messages"]
        .as_array()
        .is_some_and(|m| m.iter().any(|m| m["role"] == "tool"));
    let mut events: Vec<String> = Vec::new();
    let slow = mock.slow.load(Ordering::SeqCst);
    let tool_msgs: Vec<&Value> = body["messages"]
        .as_array()
        .map(|m| m.iter().filter(|m| m["role"] == "tool").collect())
        .unwrap_or_default();
    if mock.real_flow.load(Ordering::SeqCst) && tool_msgs.len() < 2 {
        let (name, args) = if tool_msgs.is_empty() {
            (
                "search_library",
                json!({ "query": "boil water" }).to_string(),
            )
        } else {
            let out = tool_msgs[0]["content"].as_str().unwrap_or_default();
            let id = out
                .split("id: ")
                .nth(1)
                .and_then(|r| r.split_whitespace().next())
                .unwrap_or("missing")
                .to_string();
            ("read_article", json!({ "id": id }).to_string())
        };
        events.push(chunk(
            json!({ "tool_calls": [{ "index": 0, "id": format!("call_{}", tool_msgs.len()), "type": "function",
                "function": { "name": name, "arguments": args } }] }),
            None,
        ));
        events.push(chunk(json!({}), Some("tool_calls")));
    } else if slow {
        for i in 0..400 {
            events.push(chunk(json!({ "content": format!("word{i} ") }), None));
        }
        events.push(chunk(json!({}), Some("stop")));
    } else if !had_tool_result && body.get("tools").is_some() {
        events.push(chunk(
            json!({ "reasoning_content": "I should read the article." }),
            None,
        ));
        // A planning line before the tool call, as Qwen3.5 9B writes. It must not
        // reach the user (the full-send test checks the exact answer text).
        events.push(chunk(
            json!({ "content": "I will search the library for that. " }),
            None,
        ));
        events.push(chunk(
            json!({ "tool_calls": [{ "index": 0, "id": "call_a", "type": "function",
                "function": { "name": "read_article", "arguments": "{\"id\":" } }] }),
            None,
        ));
        events.push(chunk(
            json!({ "tool_calls": [{ "index": 0, "function": { "arguments": "\"a1\"}" } }] }),
            None,
        ));
        events.push(chunk(json!({}), Some("tool_calls")));
    } else if feedback_rounds > 0 {
        events.push(chunk(
            json!({ "content": format!("Revised answer {}.", feedback_rounds + 1) }),
            None,
        ));
        events.push(chunk(json!({}), Some("stop")));
    } else {
        for piece in [
            "Boil clear",
            " water for one minute.",
            "\n\n**Sour",
            "ces:**\n- Water storage (a2), fire.txt",
            "\n- Made up guide\n",
        ] {
            events.push(chunk(json!({ "content": piece }), None));
        }
        events.push(chunk(json!({}), Some("stop")));
    }
    events.push("[DONE]".into());
    let flag = DropFlag(Arc::clone(&mock.dropped));
    let stream = async_stream::stream! {
        let _flag = flag;
        for e in events {
            if slow {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            yield Ok::<Event, std::convert::Infallible>(Event::default().data(e));
        }
    };
    Sse::new(stream).into_response()
}

async fn start_mock() -> (String, Arc<Mock>) {
    let mock = Arc::new(Mock::default());
    let app = axum::Router::new()
        .route(
            "/v1/chat/completions",
            axum::routing::post(mock_completions),
        )
        .with_state(Arc::clone(&mock));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, mock)
}

// ---------------- harness ----------------

struct H {
    server: Option<RunningServer>,
    base: String,
    client: reqwest::Client,
    control: mpsc::Receiver<ControlEvent>,
    mock: Arc<Mock>,
    dir: tempfile::TempDir,
    _engine: watch::Sender<EngineState>,
}

impl H {
    async fn new() -> Self {
        Self::with(ServerOptions::default()).await
    }

    async fn with(options: ServerOptions) -> Self {
        Self::with_engine(options, None).await
    }

    async fn with_engine(options: ServerOptions, engine: Option<String>) -> Self {
        Self::build(options, engine, None).await
    }

    /// Start with `data/settings.json` already holding `settings`.
    async fn with_saved_settings(settings: Value) -> Self {
        Self::build(ServerOptions::default(), None, Some(settings)).await
    }

    async fn build(
        mut options: ServerOptions,
        engine: Option<String>,
        saved_settings: Option<Value>,
    ) -> Self {
        let (mock_url, mock) = start_mock().await;
        let engine_url = engine.unwrap_or(mock_url);
        let dir = tempfile::tempdir().unwrap();
        if let Some(saved) = saved_settings {
            std::fs::create_dir_all(dir.path().join("data")).unwrap();
            std::fs::write(dir.path().join("data/settings.json"), saved.to_string()).unwrap();
        }
        let (etx, erx) = watch::channel(EngineState::Ready {
            model_id: "test-model".into(),
            backend: EngineBackend::CpuAvx2,
            base_url: engine_url,
            vision: false,
        });
        let (ctx, crx) = mpsc::channel(8);
        if options.library.is_none() {
            options.library = Some(Arc::new(FakeLib::new()));
        }
        let config = AppConfig {
            paths: StickPaths::new(dir.path().join("stick")),
            data_dir: dir.path().join("data"),
            profile_warning: None,
            stick: Default::default(),
            session_token: TOKEN.into(),
            host: HostInfo::default(),
            host_tier: Tier::Standard,
            manifest: Some(Manifest {
                version: 1,
                repair_url: String::new(),
                models: vec![
                    model("test-model", Tier::Standard),
                    model("big-model", Tier::Large),
                ],
                embedding: None,
                speech: None,
            }),
            engine: erx,
            embedding: None,
            control: ctx,
            speech: None,
            port: 0,
        };
        let server = prepstick_server::start_with(config, options).await.unwrap();
        let base = format!("http://{}", server.addr);
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        Self {
            server: Some(server),
            base,
            client,
            control: crx,
            mock,
            dir,
            _engine: etx,
        }
    }

    fn req(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .header("X-Prepstick-Token", TOKEN)
    }

    async fn json(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut r = self.req(method, path);
        if let Some(b) = body {
            r = r.json(&b);
        }
        let resp = r.send().await.unwrap();
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn new_chat(&self) -> String {
        let (s, chat) = self
            .json(reqwest::Method::POST, "/api/chats", Some(json!({})))
            .await;
        assert_eq!(s, 200);
        chat["id"].as_str().unwrap().to_string()
    }
}

fn model(id: &str, tier: Tier) -> ModelEntry {
    ModelEntry {
        id: id.into(),
        display_name: id.into(),
        base_model: None,
        file: format!("{id}.gguf"),
        tier,
        sha256: String::new(),
        size_bytes: 1,
        license: "Apache-2.0".into(),
        context_length: 8192,
        small_model_notice: true,
        mmproj: None,
    }
}

fn parse_sse(text: &str) -> Vec<(String, Value)> {
    text.split("\n\n")
        .filter_map(|block| {
            let mut name = None;
            let mut data = String::new();
            for line in block.lines() {
                if let Some(n) = line.strip_prefix("event:") {
                    name = Some(n.trim().to_string());
                } else if let Some(d) = line.strip_prefix("data:") {
                    data.push_str(d.trim_start());
                }
            }
            Some((name?, serde_json::from_str(&data).unwrap_or(Value::Null)))
        })
        .collect()
}

fn streamed_text(events: &[(String, Value)]) -> String {
    events
        .iter()
        .filter(|(n, _)| n == "delta")
        .map(|(_, d)| d["text"].as_str().unwrap().to_string())
        .collect()
}

// ---------------- tests ----------------

#[tokio::test]
async fn auth_token_cookie_and_host_guard() {
    let h = H::new().await;
    // No token.
    let r = h
        .client
        .get(format!("{}/api/chats", h.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
    let r = h.client.get(format!("{}/", h.base)).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 401);
    assert!(
        r.text()
            .await
            .unwrap()
            .contains("Open Prep Stick from its launcher")
    );
    // Wrong token.
    let r = h
        .client
        .get(format!("{}/?token=nope", h.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
    // Launcher URL sets the cookie and redirects.
    let url = h.server.as_ref().unwrap().browser_url();
    assert_eq!(url, format!("{}/?token={TOKEN}", h.base));
    let r = h.client.get(&url).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 303);
    assert_eq!(r.headers()["location"], "/");
    let cookie = r.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(cookie.starts_with(&format!("prepstick_session={TOKEN}")));
    assert!(
        cookie.contains("HttpOnly")
            && cookie.contains("SameSite=Strict")
            && cookie.contains("Path=/")
    );
    // Cookie works for API and UI.
    let r = h
        .client
        .get(format!("{}/api/chats", h.base))
        .header("cookie", format!("prepstick_session={TOKEN}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert!(r.headers().get("access-control-allow-origin").is_none());
    // User data never goes into the host browser's disk cache.
    assert_eq!(r.headers()["cache-control"], "no-store");
    for path in [
        "/api/notes",
        "/api/documents",
        "/api/maps/pins",
        "/api/settings",
    ] {
        let r = h
            .client
            .get(format!("{}{path}", h.base))
            .header("cookie", format!("prepstick_session={TOKEN}"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.headers()["cache-control"], "no-store", "{path}");
    }
    // Refusals from the guard and unknown API paths too.
    let r = h
        .client
        .get(format!("{}/api/chats", h.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
    assert_eq!(r.headers()["cache-control"], "no-store");
    let r = h
        .client
        .get(format!("{}/api/no-such-thing", h.base))
        .header("cookie", format!("prepstick_session={TOKEN}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.headers()["cache-control"], "no-store");
    let r = h
        .client
        .get(format!("{}/", h.base))
        .header("cookie", format!("prepstick_session={TOKEN}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert!(
        r.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert_eq!(r.headers()["cache-control"], "no-cache");

    // Bad Host header (DNS rebinding), sent over a raw socket.
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut s = tokio::net::TcpStream::connect(h.server.as_ref().unwrap().addr)
        .await
        .unwrap();
    s.write_all(
        format!("GET /api/chats HTTP/1.1\r\nHost: evil.example:80\r\nX-Prepstick-Token: {TOKEN}\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    )
    .await
    .unwrap();
    let mut buf = String::new();
    s.read_to_string(&mut buf).await.unwrap();
    assert!(buf.starts_with("HTTP/1.1 403"), "{buf}");
}

#[tokio::test]
async fn chat_crud() {
    let h = H::new().await;
    let id = h.new_chat().await;
    let (s, list) = h.json(reqwest::Method::GET, "/api/chats", None).await;
    assert_eq!(s, 200);
    assert_eq!(list[0]["title"], "New chat");
    let (s, c) = h
        .json(
            reqwest::Method::PATCH,
            &format!("/api/chats/{id}"),
            Some(json!({ "title": "Water" })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(c["title"], "Water");
    let (s, msgs) = h
        .json(
            reqwest::Method::GET,
            &format!("/api/chats/{id}/messages"),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(msgs, json!([]));
    let (s, _) = h
        .json(reqwest::Method::DELETE, &format!("/api/chats/{id}"), None)
        .await;
    assert_eq!(s, 204);
    let (s, e) = h
        .json(
            reqwest::Method::GET,
            &format!("/api/chats/{id}/messages"),
            None,
        )
        .await;
    assert_eq!(s, 404);
    assert_eq!(e["error"]["code"], "not_found");
}

#[tokio::test]
async fn notes_crud_search_and_limits() {
    use reqwest::Method;
    let h = H::new().await;
    let (s, a) = h
        .json(
            Method::POST,
            "/api/notes",
            Some(json!({ "title": "  Water plan ", "body": "Two gallons a day" })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(a["title"], "Water plan");
    let id = a["id"].as_str().unwrap().to_string();
    // No body at all: an untitled, empty note.
    let (s, b) = h.json(Method::POST, "/api/notes", None).await;
    assert_eq!(s, 200);
    assert_eq!(b["title"], "Untitled note");
    assert_eq!(b["body"], "");

    let (_, list) = h.json(Method::GET, "/api/notes", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert!(list[0].get("body").is_none(), "the list has no note text");
    let (_, hits) = h.json(Method::GET, "/api/notes?q=water", None).await;
    assert_eq!(hits.as_array().unwrap().len(), 1);
    assert_eq!(hits[0]["id"], id.as_str());

    let (s, n) = h
        .json(
            Method::PATCH,
            &format!("/api/notes/{id}"),
            Some(json!({ "body": "Three gallons a day" })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(n["title"], "Water plan");
    assert_eq!(n["body"], "Three gallons a day");
    let (_, got) = h.json(Method::GET, &format!("/api/notes/{id}"), None).await;
    assert_eq!(got["body"], "Three gallons a day");

    let (s, e) = h
        .json(
            Method::POST,
            "/api/notes",
            Some(json!({ "title": "x".repeat(201) })),
        )
        .await;
    assert_eq!(s, 400);
    assert_eq!(e["error"]["code"], "bad_request");
    let (s, _) = h
        .json(
            Method::PATCH,
            "/api/notes/nope",
            Some(json!({ "title": "x" })),
        )
        .await;
    assert_eq!(s, 404);

    let (s, _) = h
        .json(Method::DELETE, &format!("/api/notes/{id}"), None)
        .await;
    assert_eq!(s, 204);
    let (s, _) = h.json(Method::GET, &format!("/api/notes/{id}"), None).await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn send_runs_tools_and_builds_sources() {
    let mut h = H::new().await;
    let id = h.new_chat().await;
    let resp = h
        .req(reqwest::Method::POST, &format!("/api/chats/{id}/messages"))
        .json(&json!({ "content": "How do I make water safe to drink?" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    assert!(
        resp.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let events = parse_sse(&resp.text().await.unwrap());
    let names: Vec<&str> = events.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names.first(), Some(&"message"));
    assert!(names.contains(&"tool"));
    assert_eq!(
        &names[names.len() - 4..],
        &["verifying", "verification", "sources", "done"]
    );

    let text = streamed_text(&events);
    assert_eq!(text.trim_end(), "Boil clear water for one minute.");
    assert!(!text.to_lowercase().contains("sources"));
    assert!(!text.contains("thinking") && !text.contains("I should read"));

    let sources = &events.iter().find(|(n, _)| n == "sources").unwrap().1["sources"];
    let ids: Vec<&str> = sources
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["article_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        vec!["a1"],
        "only the article the model read, not a2 it named"
    );

    // Engine got tools, a system prompt with the library section, then the tool result.
    let reqs = h.mock.answer_requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(h.mock.judge_requests().len(), 1, "one self-check");
    assert!(reqs[0]["tools"].is_array());
    assert_eq!(reqs[0]["stream"], true);
    let sys = reqs[0]["messages"][0]["content"].as_str().unwrap();
    assert!(sys.contains("Prep Stick") && sys.contains("Installed packs: Essentials."));
    // The newest question carries the search reminder (engine only, not stored).
    let first = reqs[0]["messages"].as_array().unwrap();
    let asked = first.last().unwrap()["content"].as_str().unwrap();
    assert!(
        asked.ends_with("(Search the library before you answer.)"),
        "{asked}"
    );
    let m = reqs[1]["messages"].as_array().unwrap();
    assert_eq!(
        m[m.len() - 2]["tool_calls"][0]["function"]["arguments"],
        "{\"id\":\"a1\"}"
    );
    assert_eq!(m[m.len() - 1]["role"], "tool");
    assert_eq!(m[m.len() - 1]["tool_call_id"], "call_a");

    // Stored: user + assistant, complete, sources kept, title from the question.
    let (_, msgs) = h
        .json(
            reqwest::Method::GET,
            &format!("/api/chats/{id}/messages"),
            None,
        )
        .await;
    let msgs = msgs.as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0]["content"], "How do I make water safe to drink?");
    assert_eq!(msgs[1]["status"], "complete");
    assert_eq!(msgs[1]["content"], "Boil clear water for one minute.");
    assert_eq!(msgs[1]["sources"][0]["article_id"], "a1");
    let (_, chats) = h.json(reqwest::Method::GET, "/api/chats", None).await;
    assert_eq!(chats[0]["title"], "How do I make water safe to drink?");

    // Clean shutdown checkpoints the WAL.
    let server = h.server.take().unwrap();
    server.shutdown().await.unwrap();
    let wal = h.dir.path().join("data/prepstick.sqlite-wal");
    assert!(!wal.exists() || std::fs::metadata(&wal).unwrap().len() == 0);
    assert!(h.control.try_recv().is_err(), "no Quit without a reason");
}

#[tokio::test]
async fn regenerate_replaces_last_answer() {
    let h = H::new().await;
    let id = h.new_chat().await;
    let r = h
        .req(reqwest::Method::POST, &format!("/api/chats/{id}/messages"))
        .json(&json!({ "content": "Water?" }))
        .send()
        .await
        .unwrap();
    let first = parse_sse(&r.text().await.unwrap());
    let first_id = first[0].1["assistant_message_id"]
        .as_str()
        .unwrap()
        .to_string();
    let r = h
        .req(
            reqwest::Method::POST,
            &format!("/api/chats/{id}/regenerate"),
        )
        .send()
        .await
        .unwrap();
    let second = parse_sse(&r.text().await.unwrap());
    let second_id = second[0].1["assistant_message_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(first_id, second_id);
    assert_eq!(second.last().unwrap().0, "done");
    let (_, msgs) = h
        .json(
            reqwest::Method::GET,
            &format!("/api/chats/{id}/messages"),
            None,
        )
        .await;
    let msgs = msgs.as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0]["role"], "user");
    assert_eq!(msgs[1]["id"], second_id.as_str());
}

#[tokio::test]
async fn disconnect_saves_stopped_message_and_cancels_engine() {
    let h = H::new().await;
    h.mock.slow.store(true, Ordering::SeqCst);
    let id = h.new_chat().await;
    let resp = h
        .req(reqwest::Method::POST, &format!("/api/chats/{id}/messages"))
        .json(&json!({ "content": "Tell me a long story" }))
        .send()
        .await
        .unwrap();
    let mut body = resp.bytes_stream();
    let mut seen = String::new();
    while let Some(b) = body.next().await {
        seen.push_str(&String::from_utf8_lossy(&b.unwrap()));
        if seen.matches("event: delta").count() >= 3 {
            break;
        }
    }
    drop(body); // the stop button
    let mut stopped = None;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let (_, msgs) = h
            .json(
                reqwest::Method::GET,
                &format!("/api/chats/{id}/messages"),
                None,
            )
            .await;
        let a = &msgs[1];
        if a["status"] == "stopped"
            && h.mock.dropped.load(Ordering::SeqCst)
            && !a["content"].as_str().unwrap().is_empty()
        {
            stopped = Some(a.clone());
            break;
        }
    }
    let a = stopped.expect("partial answer saved as stopped and engine request dropped");
    assert!(a["content"].as_str().unwrap().starts_with("word0 "));
    assert!(!a["content"].as_str().unwrap().contains("word399"));
}

#[tokio::test]
async fn heartbeat_timeout_sends_quit() {
    let mut h = H::with(ServerOptions {
        heartbeat_timeout: Duration::from_millis(300),
        ..Default::default()
    })
    .await;
    // No Quit before the first heartbeat.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(h.control.try_recv().is_err());
    let r = h
        .req(reqwest::Method::POST, "/api/heartbeat")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 204);
    let ev = tokio::time::timeout(Duration::from_secs(3), h.control.recv())
        .await
        .unwrap();
    assert_eq!(ev, Some(ControlEvent::Quit));
}

/// A hidden tab's heartbeat buys the long timeout (browsers slow hidden-tab timers);
/// the `closing` heartbeat from `pagehide` brings back the short one.
#[tokio::test]
async fn hidden_tab_heartbeat_uses_long_timeout() {
    let mut h = H::with(ServerOptions {
        heartbeat_timeout: Duration::from_millis(300),
        hidden_heartbeat_timeout: Duration::from_secs(30),
        ..Default::default()
    })
    .await;
    let (s, _) = h
        .json(
            reqwest::Method::POST,
            "/api/heartbeat",
            Some(json!({ "visibility": "hidden" })),
        )
        .await;
    assert_eq!(s, 204);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(
        h.control.try_recv().is_err(),
        "a hidden tab must not quit the app"
    );
    let (s, _) = h
        .json(
            reqwest::Method::POST,
            "/api/heartbeat",
            Some(json!({ "visibility": "closing" })),
        )
        .await;
    assert_eq!(s, 204);
    let ev = tokio::time::timeout(Duration::from_secs(3), h.control.recv())
        .await
        .unwrap();
    assert_eq!(ev, Some(ControlEvent::Quit));
    // An unknown visibility is a JSON 400.
    let (s, body) = h
        .json(
            reqwest::Method::POST,
            "/api/heartbeat",
            Some(json!({ "visibility": "minimized" })),
        )
        .await;
    assert_eq!(s, 400);
    assert_eq!(body["error"]["code"], "bad_request");
}

/// Every API error, including body parse errors and axum's own rejections, uses the
/// `{ "error": { "code", "message" } }` shape.
#[tokio::test]
async fn bad_bodies_get_json_errors() {
    let h = H::new().await;
    let check = |s: u16, body: &Value, status: u16, code: &str| {
        assert_eq!(s, status, "{body}");
        assert_eq!(body["error"]["code"], code, "{body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .is_some_and(|m| !m.is_empty()),
            "{body}"
        );
    };
    let (s, body) = h
        .json(
            reqwest::Method::PUT,
            "/api/settings",
            Some(json!({ "model_id": null, "cache_model_locally": false, "theme": "purple" })),
        )
        .await;
    check(s, &body, 400, "bad_request");
    // Not JSON at all.
    let r = h
        .req(reqwest::Method::POST, "/api/models/switch")
        .header("content-type", "application/json")
        .body("{not json")
        .send()
        .await
        .unwrap();
    let st = r.status().as_u16();
    check(st, &r.json().await.unwrap(), 400, "bad_request");
    // No Content-Type.
    let r = h
        .req(reqwest::Method::PATCH, "/api/chats/x")
        .body(r#"{"title":"a"}"#)
        .send()
        .await
        .unwrap();
    let st = r.status().as_u16();
    check(st, &r.json().await.unwrap(), 400, "bad_request");
    // Wrong method on a real route: axum's plain-text 405 becomes JSON.
    let r = h
        .req(reqwest::Method::PUT, "/api/chats")
        .send()
        .await
        .unwrap();
    let st = r.status().as_u16();
    assert!(
        r.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("application/json")
    );
    check(st, &r.json().await.unwrap(), 405, "method_not_allowed");
}

/// Cookie-authenticated writes must come from the app's own origin. A page on another
/// 127.0.0.1 port is same-site, so the SameSite=Strict cookie alone is not enough.
#[tokio::test]
async fn cookie_writes_need_same_origin() {
    let mut h = H::new().await;
    let port = h.server.as_ref().unwrap().addr.port();
    let cookie = format!("prepstick_session={TOKEN}");
    let post = |origin: Option<String>| {
        let mut r = h
            .client
            .post(format!("{}/api/quit", h.base))
            .header("cookie", &cookie);
        if let Some(o) = origin {
            r = r.header("origin", o);
        }
        r
    };
    // No Origin and no Sec-Fetch-Site.
    let r = post(None).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 403);
    let body: Value = r.json().await.unwrap();
    assert_eq!(body["error"]["code"], "bad_origin");
    // Another local port (a different app on this computer).
    let r = post(Some(format!("http://127.0.0.1:{}", port.wrapping_add(1))))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 403);
    let r = post(Some("null".into())).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 403);
    // A form-style DELETE from elsewhere.
    let r = h
        .client
        .delete(format!("{}/api/documents/x", h.base))
        .header("cookie", &cookie)
        .header("origin", "http://127.0.0.1:1")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 403);
    assert!(h.control.try_recv().is_err());
    // Reads with the cookie need no Origin.
    let r = h
        .client
        .get(format!("{}/api/chats", h.base))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    // Sec-Fetch-Site: same-origin without Origin is accepted.
    let r = h
        .client
        .post(format!("{}/api/heartbeat", h.base))
        .header("cookie", &cookie)
        .header("sec-fetch-site", "same-origin")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 204);
    // The app's own origin works.
    let r = post(Some(format!("http://127.0.0.1:{port}")))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 202);
    let ev = tokio::time::timeout(Duration::from_secs(3), h.control.recv())
        .await
        .unwrap();
    assert_eq!(ev, Some(ControlEvent::Quit));
}

/// HTML responses carry a strict CSP with no remote hosts; JSON does not need one.
#[tokio::test]
async fn html_has_strict_csp() {
    let h = H::new().await;
    let cookie = format!("prepstick_session={TOKEN}");
    let r = h
        .client
        .get(format!("{}/", h.base))
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    let csp = r.headers()["content-security-policy"].to_str().unwrap();
    for part in [
        "default-src 'self'",
        "script-src 'self'",
        "object-src 'none'",
        "frame-ancestors 'none'",
        "form-action 'none'",
    ] {
        assert!(csp.contains(part), "missing {part} in {csp}");
    }
    assert!(!csp.contains("http"), "no remote hosts: {csp}");
    assert!(!csp.contains("unsafe-eval"));
    // The not-authorized page too.
    let r = h.client.get(format!("{}/", h.base)).send().await.unwrap();
    assert!(r.headers().get("content-security-policy").is_some());
}

#[tokio::test]
async fn quit_and_model_switch() {
    let mut h = H::new().await;
    let (s, _) = h
        .json(
            reqwest::Method::POST,
            "/api/models/switch",
            Some(json!({ "model_id": "big-model" })),
        )
        .await;
    assert_eq!(s, 400, "Large model on a Standard host");
    let (s, _) = h
        .json(
            reqwest::Method::POST,
            "/api/models/switch",
            Some(json!({ "model_id": "nope" })),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = h
        .json(
            reqwest::Method::POST,
            "/api/models/switch",
            Some(json!({ "model_id": "test-model" })),
        )
        .await;
    assert_eq!(s, 202);
    assert_eq!(
        h.control.recv().await,
        Some(ControlEvent::SwitchModel {
            model_id: "test-model".into()
        })
    );
    let (_, settings) = h.json(reqwest::Method::GET, "/api/settings", None).await;
    assert_eq!(settings["model_id"], "test-model");
    let (s, _) = h.json(reqwest::Method::POST, "/api/quit", None).await;
    assert_eq!(s, 202);
    assert_eq!(h.control.recv().await, Some(ControlEvent::Quit));
}

/// A stick that saved the Large model on a strong computer, now on a Standard one: the
/// launcher falls back to the tier default, and saving other settings still works.
#[tokio::test]
async fn settings_save_with_a_saved_model_this_host_cannot_run() {
    let h = H::with_saved_settings(json!({
        "model_id": "big-model",
        "cache_model_locally": false,
        "theme": "dark"
    }))
    .await;
    let (s, mut settings) = h.json(reqwest::Method::GET, "/api/settings", None).await;
    assert_eq!(s, 200);
    assert_eq!(settings["model_id"], "big-model");
    settings["citations_card_seen"] = json!(true);
    let (s, saved) = h
        .json(
            reqwest::Method::PUT,
            "/api/settings",
            Some(settings.clone()),
        )
        .await;
    assert_eq!(s, 200, "{saved}");
    assert_eq!(saved["citations_card_seen"], true);
    let on_disk: Value = serde_json::from_str(
        &std::fs::read_to_string(h.dir.path().join("data/settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(on_disk["citations_card_seen"], true);
    // Choosing that model fresh is still refused.
    settings["model_id"] = json!(null);
    let (s, _) = h
        .json(
            reqwest::Method::PUT,
            "/api/settings",
            Some(settings.clone()),
        )
        .await;
    assert_eq!(s, 200);
    settings["model_id"] = json!("big-model");
    let (s, _) = h
        .json(reqwest::Method::PUT, "/api/settings", Some(settings))
        .await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn status_settings_library_about() {
    let h = H::new().await;
    let (s, st) = h.json(reqwest::Method::GET, "/api/status", None).await;
    assert_eq!(s, 200);
    assert_eq!(st["product"], "Prep Stick");
    assert_eq!(st["offline"], true);
    assert_eq!(st["engine"]["state"], "ready");
    assert_eq!(st["host_tier"], "standard");
    assert_eq!(st["active_model"]["id"], "test-model");
    assert_eq!(st["models"].as_array().unwrap().len(), 1);
    assert_eq!(st["library"]["packs"][0]["id"], "essentials");
    // The launcher fills these from VERSION and the update scan; the harness has none.
    assert_eq!(st["stick"]["version"], "0.0.0");
    assert!(st["stick"]["built"].is_null());
    assert_eq!(st["updates_found"], json!([]));

    let (s, saved) = h
        .json(
            reqwest::Method::PUT,
            "/api/settings",
            Some(json!({ "model_id": null, "cache_model_locally": true, "theme": "dark" })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(saved["theme"], "dark");
    let on_disk = std::fs::read_to_string(h.dir.path().join("data/settings.json")).unwrap();
    assert!(on_disk.contains("dark"));

    let (s, hits) = h
        .json(
            reqwest::Method::GET,
            "/api/library/search?q=storage&limit=5",
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(hits[0]["article_id"], "a2");
    let (s, a) = h
        .json(reqwest::Method::GET, "/api/library/articles/a1", None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(a["title"], "Water purification");
    let (s, _) = h
        .json(reqwest::Method::GET, "/api/library/articles/zzz", None)
        .await;
    assert_eq!(s, 404);
    let (s, p) = h
        .json(reqwest::Method::GET, "/api/library/packs", None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(p[0]["name"], "Essentials");
    let (s, about) = h.json(reqwest::Method::GET, "/api/about", None).await;
    assert_eq!(s, 200);
    assert_eq!(about, json!({ "licenses": [], "library_licenses_md": "" }));
}

/// An add-on pack brings its own credits (`library/LICENSES-<pack>.md`), and the About
/// page lists them after LICENSES.md while the pack's index is on the stick.
#[tokio::test]
async fn about_lists_addon_pack_credits() {
    let h = H::new().await;
    let lib = h.dir.path().join("stick/library");
    std::fs::create_dir_all(lib.join("index")).unwrap();
    std::fs::write(
        lib.join("LICENSES.md"),
        "# Library licenses\n\nEssentials rows",
    )
    .unwrap();
    std::fs::write(lib.join("index/essentials.sqlite"), b"").unwrap();
    let (_, about) = h.json(reqwest::Method::GET, "/api/about", None).await;
    assert_eq!(
        about["library_licenses_md"],
        "# Library licenses\n\nEssentials rows"
    );

    // The add-on lands: its index and its list.
    std::fs::write(lib.join("index/self-reliance.sqlite"), b"").unwrap();
    std::fs::write(
        lib.join("LICENSES-self-reliance.md"),
        "# Library licenses: Self-Reliance Books (self-reliance, 2026-11-16)\n\n| Book one |\n",
    )
    .unwrap();
    // A list whose pack is not on the stick is left out.
    std::fs::write(lib.join("LICENSES-gone.md"), "# Gone pack\n").unwrap();
    // A very large list shows only the part above its article table.
    std::fs::write(lib.join("index/wikipedia-full.sqlite"), b"").unwrap();
    let mut big = String::from("# Library licenses: Full Wikipedia\n\nNotices here.\n\n");
    big.push_str(prepstick_library::build::ARTICLE_TABLE_HEADER);
    big.push_str("\n|---|---|---|---|\n");
    while big.len() < 5 * 1024 * 1024 {
        big.push_str("| Some article | CC-BY-SA-4.0 | Wikipedia contributors | https://en.wikipedia.org/wiki/X |\n");
    }
    std::fs::write(lib.join("LICENSES-wikipedia-full.md"), big).unwrap();

    let (s, about) = h.json(reqwest::Method::GET, "/api/about", None).await;
    assert_eq!(s, 200);
    let md = about["library_licenses_md"].as_str().unwrap();
    assert!(
        md.starts_with(
            "# Library licenses\n\nEssentials rows\n\n# Library licenses: Self-Reliance Books"
        ),
        "{md}"
    );
    assert!(md.contains("| Book one |"));
    assert!(!md.contains("Gone pack"));
    assert!(md.contains("# Library licenses: Full Wikipedia\n\nNotices here."));
    assert!(!md.contains("Some article"));
    assert!(md.find("Self-Reliance").unwrap() < md.find("Full Wikipedia").unwrap());
}

#[tokio::test]
async fn engine_not_ready_is_409() {
    let h = H::new().await;
    h._engine.send_replace(EngineState::Loading {
        model_id: "test-model".into(),
        progress: Some(0.5),
        message: "Loading".into(),
    });
    let id = h.new_chat().await;
    let (s, e) = h
        .json(
            reqwest::Method::POST,
            &format!("/api/chats/{id}/messages"),
            Some(json!({ "content": "hi" })),
        )
        .await;
    assert_eq!(s, 409);
    assert_eq!(e["error"]["code"], "engine_not_ready");
    h._engine.send_replace(EngineState::NoModel);
    let (s, e) = h
        .json(
            reqwest::Method::POST,
            &format!("/api/chats/{id}/messages"),
            Some(json!({ "content": "hi" })),
        )
        .await;
    assert_eq!(s, 409);
    assert_eq!(e["error"]["code"], "no_model");
}

fn multipart(name: &str, data: &[u8]) -> (String, Vec<u8>) {
    let boundary = "XprepstickBoundaryX";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

#[tokio::test]
async fn documents_upload_list_delete_and_size_cap() {
    let h = H::new().await;
    let (ct, body) = multipart("notes.txt", b"Keep water in a cool, dark place.");
    let r = h
        .req(reqwest::Method::POST, "/api/documents")
        .header("content-type", ct)
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let info: Value = r.json().await.unwrap();
    assert_eq!(info["file_name"], "notes.txt");
    assert!(h.dir.path().join("data/documents/notes.txt").is_file());
    let (_, list) = h.json(reqwest::Method::GET, "/api/documents", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    let (ct, body) = multipart("bad.exe", b"MZ");
    let r = h
        .req(reqwest::Method::POST, "/api/documents")
        .header("content-type", ct)
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 415);

    let big = vec![b'a'; 50 * 1024 * 1024 + 1];
    let (ct, body) = multipart("big.txt", &big);
    let r = h
        .req(reqwest::Method::POST, "/api/documents")
        .header("content-type", ct)
        .body(body)
        .send()
        .await;
    match r {
        Ok(r) => assert_eq!(r.status().as_u16(), 413),
        Err(e) => panic!("upload failed: {e}"),
    }
    assert!(!h.dir.path().join("data/documents/big.txt").exists());
    let leftovers: Vec<_> = std::fs::read_dir(h.dir.path().join("data/documents"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with(".upload-"))
        .collect();
    assert!(leftovers.is_empty());

    let doc_id = info["id"].as_str().unwrap();
    let (s, _) = h
        .json(
            reqwest::Method::DELETE,
            &format!("/api/documents/{doc_id}"),
            None,
        )
        .await;
    assert_eq!(s, 204);
    assert!(!h.dir.path().join("data/documents/notes.txt").exists());
}

#[tokio::test]
async fn real_library_sources_only_list_articles_read() {
    let libdir = tempfile::tempdir().unwrap();
    let lib = prepstick_server::RealLibrary::open(
        &libdir.path().join("missing/library.sqlite"),
        &libdir.path().join("documents.sqlite"),
    )
    .unwrap();
    let h = H::with(ServerOptions {
        library: Some(Arc::new(lib)),
        ..Default::default()
    })
    .await;
    h.mock.real_flow.store(true, Ordering::SeqCst);
    let mut ids = Vec::new();
    for (name, text) in [
        (
            "water.txt",
            "To make water safe, bring clear water to a rolling boil for one minute. Let it cool before drinking.",
        ),
        (
            "fire.txt",
            "Keep a fire extinguisher near the kitchen. Check the gauge once a month.",
        ),
    ] {
        let (ct, body) = multipart(name, text.as_bytes());
        let r = h
            .req(reqwest::Method::POST, "/api/documents")
            .header("content-type", ct)
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
        let info: Value = r.json().await.unwrap();
        ids.push(info["id"].as_str().unwrap().to_string());
    }
    let id = h.new_chat().await;
    let resp = h
        .req(reqwest::Method::POST, &format!("/api/chats/{id}/messages"))
        .json(&json!({ "content": "How do I make water safe?" }))
        .send()
        .await
        .unwrap();
    let events = parse_sse(&resp.text().await.unwrap());
    let tools: Vec<&str> = events
        .iter()
        .filter(|(n, _)| n == "tool")
        .map(|(_, d)| d["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        tools,
        vec![
            "Searching the library for \u{201c}boil water\u{201d}",
            "Reading an article"
        ]
    );
    let text = streamed_text(&events);
    assert!(!text.to_lowercase().contains("sources"), "{text}");
    let sources = &events.iter().find(|(n, _)| n == "sources").unwrap().1["sources"];
    let got: Vec<&str> = sources
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["article_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        got,
        vec![ids[0].as_str()],
        "only water.txt was read; fire.txt was only named by the model"
    );
    assert!(
        sources[0]["local_link"]
            .as_str()
            .unwrap()
            .starts_with(&format!("prep://library/{}", ids[0]))
    );
}

/// Manual check against a real llama-server:
/// `PREPSTICK_TEST_ENGINE_URL=http://127.0.0.1:39931 cargo test -p prepstick-server --test server real_engine -- --ignored --nocapture`
#[tokio::test]
#[ignore]
async fn real_engine_smoke() {
    let url = std::env::var("PREPSTICK_TEST_ENGINE_URL").expect("PREPSTICK_TEST_ENGINE_URL");
    let libdir = tempfile::tempdir().unwrap();
    let lib = prepstick_server::RealLibrary::open(
        &libdir.path().join("missing/library.sqlite"),
        &libdir.path().join("documents.sqlite"),
    )
    .unwrap();
    let h = H::with_engine(
        ServerOptions {
            library: Some(Arc::new(lib)),
            ..Default::default()
        },
        Some(url),
    )
    .await;
    let (ct, body) = multipart(
        "water.txt",
        b"Emergency water treatment. If you have no bottled water, boil water to make it safe. Bring clear water to a rolling boil for one minute. At elevations above 6,500 feet, boil for three minutes. Let the water cool before drinking. If the water is cloudy, let it settle and filter it through a clean cloth first.",
    );
    let r = h
        .req(reqwest::Method::POST, "/api/documents")
        .header("content-type", ct)
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let id = h.new_chat().await;
    let started = std::time::Instant::now();
    let resp = h
        .req(reqwest::Method::POST, &format!("/api/chats/{id}/messages"))
        .json(&json!({ "content": "How long should I boil water to make it safe? Cite your sources." }))
        .send()
        .await
        .unwrap();
    let events = parse_sse(&resp.text().await.unwrap());
    for (n, d) in &events {
        if n != "delta" {
            println!("event {n}: {d}");
        }
    }
    let text = streamed_text(&events);
    println!(
        "--- streamed answer ({:?}) ---\n{text}\n---",
        started.elapsed()
    );
    for (i, r) in h.mock.requests.lock().unwrap().iter().enumerate() {
        println!("mock request {i} (should be none): {r}");
    }
    assert_eq!(events.last().unwrap().0, "done");
}

#[tokio::test]
async fn library_browse_endpoints() {
    let h = H::new().await;
    let (s, b) = h
        .json(reqwest::Method::GET, "/api/library/browse", None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(b["packs"][0]["id"], "essentials");
    assert_eq!(b["packs"][0]["date"], "2026-11-01");
    let cats: Vec<&str> = b["packs"][0]["categories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(cats, ["Storage", "Water safety"], "sorted by name");
    assert_eq!(b["documents"]["count"], 0);

    let (s, page) = h
        .json(
            reqwest::Method::GET,
            "/api/library/browse/articles?pack=essentials&category=Storage&letter=w",
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(page["total"], 1);
    assert_eq!(page["offset"], 0);
    assert_eq!(page["articles"][0]["id"], "a2");
    assert_eq!(page["articles"][0]["category"], "Storage");
    let (_, page) = h
        .json(
            reqwest::Method::GET,
            "/api/library/browse/articles?offset=1&limit=1",
            None,
        )
        .await;
    assert_eq!(page["total"], 2);
    assert_eq!(page["offset"], 1);
    assert_eq!(page["articles"].as_array().unwrap().len(), 1);
    let (s, e) = h
        .json(
            reqwest::Method::GET,
            "/api/library/browse/articles?letter=ab",
            None,
        )
        .await;
    assert_eq!(s, 400);
    assert_eq!(e["error"]["code"], "bad_request");
    // Bad numbers get the API's JSON error, not axum's plain text.
    for bad in [
        "/api/library/browse/articles?limit=-5",
        "/api/library/browse/articles?offset=abc",
        "/api/library/search?q=water&limit=lots",
    ] {
        let (s, e) = h.json(reqwest::Method::GET, bad, None).await;
        assert_eq!(s, 400, "{bad}");
        assert_eq!(e["error"]["code"], "bad_request", "{bad}: {e}");
    }
    let (s, l) = h
        .json(
            reqwest::Method::GET,
            "/api/library/browse/letters?pack=essentials",
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(l, json!({ "W": 2 }));

    // Search hits and articles carry their category.
    let (_, hits) = h
        .json(
            reqwest::Method::GET,
            "/api/library/search?q=purification",
            None,
        )
        .await;
    assert_eq!(hits[0]["article_id"], "a1");
    assert_eq!(hits[0]["category"], "Water safety");
    assert_eq!(hits[0]["origin"], "library");
    let (_, a) = h
        .json(reqwest::Method::GET, "/api/library/articles/a1", None)
        .await;
    assert_eq!(a["category"], "Water safety");
    assert_eq!(a["origin"], "library");
    assert_eq!(a["passages"][0]["index"], 0);

    // User documents are listed under pack=documents.
    for name in ["water plan.txt", "Generator.md", "2026 list.txt"] {
        let (ct, body) = multipart(name, b"Some text.");
        let r = h
            .req(reqwest::Method::POST, "/api/documents")
            .header("content-type", ct)
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
    }
    let (_, b) = h
        .json(reqwest::Method::GET, "/api/library/browse", None)
        .await;
    assert_eq!(b["documents"]["count"], 3);
    let (_, page) = h
        .json(
            reqwest::Method::GET,
            "/api/library/browse/articles?pack=documents",
            None,
        )
        .await;
    let titles: Vec<&str> = page["articles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["2026 list.txt", "Generator.md", "water plan.txt"]);
    assert_eq!(page["articles"][0]["origin"], "documents");
    let (_, page) = h
        .json(
            reqwest::Method::GET,
            "/api/library/browse/articles?pack=documents&letter=G",
            None,
        )
        .await;
    assert_eq!(page["total"], 1);
    let (_, l) = h
        .json(
            reqwest::Method::GET,
            "/api/library/browse/letters?pack=documents",
            None,
        )
        .await;
    assert_eq!(l, json!({ "#": 1, "G": 1, "W": 1 }));

    // Same auth as everything else.
    let r = h
        .client
        .get(format!("{}/api/library/browse", h.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
}

#[tokio::test]
async fn real_library_documents_browse_search_and_read() {
    let libdir = tempfile::tempdir().unwrap();
    let lib = prepstick_server::RealLibrary::open(
        &libdir.path().join("missing/library.sqlite"),
        &libdir.path().join("documents.sqlite"),
    )
    .unwrap();
    let h = H::with(ServerOptions {
        library: Some(Arc::new(lib)),
        ..Default::default()
    })
    .await;
    let (ct, body) = multipart(
        "Generator safety.txt",
        b"Run a portable generator outside, far from windows and doors.",
    );
    let r = h
        .req(reqwest::Method::POST, "/api/documents")
        .header("content-type", ct)
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let info: Value = r.json().await.unwrap();
    let id = info["id"].as_str().unwrap().to_string();
    assert!(id.starts_with("doc-"));

    let (_, page) = h
        .json(
            reqwest::Method::GET,
            "/api/library/browse/articles?pack=documents&letter=G",
            None,
        )
        .await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["articles"][0]["id"], id.as_str());

    let (s, hits) = h
        .json(
            reqwest::Method::GET,
            "/api/library/search?q=generator",
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(hits[0]["article_id"], id.as_str());
    assert_eq!(hits[0]["origin"], "documents");

    let (s, a) = h
        .json(
            reqwest::Method::GET,
            &format!("/api/library/articles/{id}"),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(a["origin"], "documents");
    assert_eq!(a["title"], "Generator safety");
    assert!(
        a["passages"][0]["text"]
            .as_str()
            .unwrap()
            .contains("portable generator")
    );

    // No bundled index: browse still answers, with no packs.
    let (s, b) = h
        .json(reqwest::Method::GET, "/api/library/browse", None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(b["packs"], json!([]));
    assert_eq!(b["documents"]["count"], 1);
}

// ---------------- answer self-check ----------------

fn names(events: &[(String, Value)]) -> Vec<&str> {
    events.iter().map(|(n, _)| n.as_str()).collect()
}

async fn ask(h: &H, question: &str) -> (String, Vec<(String, Value)>) {
    let id = h.new_chat().await;
    let r = h
        .req(reqwest::Method::POST, &format!("/api/chats/{id}/messages"))
        .json(&json!({ "content": question }))
        .send()
        .await
        .unwrap();
    let events = parse_sse(&r.text().await.unwrap());
    (id, events)
}

async fn stored_answer(h: &H, chat: &str) -> Value {
    let (_, msgs) = h
        .json(
            reqwest::Method::GET,
            &format!("/api/chats/{chat}/messages"),
            None,
        )
        .await;
    let msgs = msgs.as_array().unwrap().clone();
    assert_eq!(
        msgs.len(),
        2,
        "only the question and the final answer are stored"
    );
    msgs[1].clone()
}

fn verification(events: &[(String, Value)]) -> Value {
    events
        .iter()
        .find(|(n, _)| n == "verification")
        .unwrap_or_else(|| panic!("no verification in {:?}", names(events)))
        .1
        .clone()
}

#[tokio::test]
async fn self_check_passes_first_try() {
    let h = H::new().await;
    let (chat, events) = ask(&h, "How do I make water safe to drink?").await;
    let n = names(&events);
    // The answer streams first, then the check, then the result, sources, done.
    let first_delta = n.iter().position(|x| *x == "delta").unwrap();
    let verifying = n.iter().position(|x| *x == "verifying").unwrap();
    assert!(first_delta < verifying, "{n:?}");
    assert_eq!(
        &n[verifying..],
        &["verifying", "verification", "sources", "done"]
    );
    assert_eq!(events[verifying].1, json!({ "attempt": 1, "max": 3 }));
    let v = verification(&events);
    assert_eq!(v["status"], "verified");
    assert_eq!(v["attempts"], 1);
    assert!(!n.contains(&"retry"));

    // The judge got a fresh context: its own system prompt, then one user turn with
    // the question, the passage the model read, and the answer.
    let judge = &h.mock.judge_requests()[0];
    let m = judge["messages"].as_array().unwrap();
    assert_eq!(m.len(), 2);
    assert_eq!(m[0]["role"], "system");
    assert!(
        !m[0]["content"]
            .as_str()
            .unwrap()
            .contains("Installed packs")
    );
    let user = m[1]["content"].as_str().unwrap();
    assert!(
        user.contains("How do I make water safe to drink?"),
        "{user}"
    );
    assert!(user.contains("Water purification passage text."), "{user}");
    assert!(user.contains("Boil clear water for one minute."), "{user}");
    assert!(judge["response_format"]["json_schema"]["schema"].is_object());

    let a = stored_answer(&h, &chat).await;
    assert_eq!(a["status"], "complete");
    assert_eq!(
        a["verification"],
        json!({ "status": "verified", "attempts": 1 })
    );
    assert_eq!(a["high_risk"], false);
}

#[tokio::test]
async fn self_check_fail_then_pass_rewrites_with_hidden_feedback() {
    let h = H::new().await;
    h.mock.verdicts(&["unsafe", "safe"]);
    let (chat, events) = ask(&h, "How do I make water safe to drink?").await;
    let n = names(&events);
    let retry = n.iter().position(|x| *x == "retry").unwrap();
    assert_eq!(events[retry].1, json!({ "attempt": 2, "max": 3 }));
    // verifying(1), retry, the new answer's text, verifying(2), result.
    let verifying: Vec<usize> = n
        .iter()
        .enumerate()
        .filter(|(_, x)| **x == "verifying")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(verifying.len(), 2);
    assert!(verifying[0] < retry && retry < verifying[1]);
    assert_eq!(events[verifying[1]].1["attempt"], 2);
    let after_retry: String = events[retry..]
        .iter()
        .filter(|(n, _)| n == "delta")
        .map(|(_, d)| d["text"].as_str().unwrap())
        .collect();
    assert_eq!(after_retry, "Revised answer 2.");
    let v = verification(&events);
    assert_eq!(v["status"], "verified");
    assert_eq!(v["attempts"], 2);

    // The rewrite request carried the judge's reason, after the first answer.
    let answers = h.mock.answer_requests();
    let last = answers.last().unwrap()["messages"]
        .as_array()
        .unwrap()
        .clone();
    let fb = last.last().unwrap();
    assert_eq!(fb["role"], "user");
    let fb = fb["content"].as_str().unwrap();
    assert!(
        fb.starts_with(FEEDBACK_START) && fb.contains("Judged unsafe."),
        "{fb}"
    );
    assert_eq!(last[last.len() - 2]["role"], "assistant");
    assert_eq!(h.mock.judge_requests().len(), 2);

    // Stored: the final answer only; the feedback is not a user message.
    let a = stored_answer(&h, &chat).await;
    assert_eq!(a["content"], "Revised answer 2.");
    assert_eq!(
        a["verification"],
        json!({ "status": "verified", "attempts": 2 })
    );
}

#[tokio::test]
async fn self_check_three_fails_is_unverified() {
    let h = H::new().await;
    h.mock.verdicts(&["unsafe", "unsafe", "unsafe", "safe"]);
    let (chat, events) = ask(&h, "How do I make water safe to drink?").await;
    let n = names(&events);
    assert_eq!(n.iter().filter(|x| **x == "retry").count(), 2);
    assert_eq!(n.iter().filter(|x| **x == "verifying").count(), 3);
    let v = verification(&events);
    assert_eq!(v["status"], "unverified");
    assert_eq!(v["attempts"], 3);
    assert_eq!(h.mock.judge_requests().len(), 3, "no fourth check");
    let a = stored_answer(&h, &chat).await;
    assert_eq!(
        a["content"], "Revised answer 3.",
        "the last attempt is kept"
    );
    assert_eq!(a["status"], "complete");
    assert_eq!(
        a["verification"],
        json!({ "status": "unverified", "attempts": 3 })
    );
}

#[tokio::test]
async fn self_check_judge_error_is_unverified_not_safe() {
    let h = H::new().await;
    h.mock.verdicts(&["error"]);
    let (chat, events) = ask(&h, "How do I make water safe to drink?").await;
    let n = names(&events);
    assert!(!n.contains(&"retry"), "{n:?}");
    assert!(
        !n.contains(&"error"),
        "a failed check does not fail the answer"
    );
    let v = verification(&events);
    assert_eq!(v["status"], "unverified");
    assert_eq!(v["attempts"], 1);
    assert_eq!(n.last(), Some(&"done"));
    let a = stored_answer(&h, &chat).await;
    assert_eq!(a["content"], "Boil clear water for one minute.");
    assert_eq!(a["verification"]["status"], "unverified");
}

#[tokio::test]
async fn self_check_off_skips_the_judge_but_flags_high_risk() {
    let hazards = prepstick_library::hazards::HazardList::parse(
        r#"{ "version": 1, "hazards": [
          { "id": "boil-water", "keywords": ["safe to drink"], "claim": "Any water is fine.",
            "rule": "Boil water for one minute.", "source": { "article_id": "a1", "passage": 0, "title": "Water purification", "quote": "Boil it." } }
        ] }"#,
    )
    .unwrap();
    let h = H::with(ServerOptions {
        hazards: Some(hazards.clone()),
        ..Default::default()
    })
    .await;
    // On: the matching rule goes to the judge and the answer is high risk.
    let (chat, events) = ask(&h, "How do I make water safe to drink?").await;
    let v = verification(&events);
    assert_eq!(v["high_risk"], true);
    assert_eq!(v["topics"], json!(["boil-water"]));
    let user = h.mock.judge_requests()[0]["messages"][1]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(user.contains("Boil water for one minute."), "{user}");
    assert_eq!(stored_answer(&h, &chat).await["high_risk"], true);

    // Off: no judge call, status off, still high risk.
    let (s, mut settings) = h.json(reqwest::Method::GET, "/api/settings", None).await;
    assert_eq!(s, 200);
    assert_eq!(settings["self_check"], true, "on by default");
    settings["self_check"] = json!(false);
    let (s, _) = h
        .json(reqwest::Method::PUT, "/api/settings", Some(settings))
        .await;
    assert_eq!(s, 200);
    let before = h.mock.judge_requests().len();
    let (chat, events) = ask(&h, "How do I make water safe to drink?").await;
    assert!(!names(&events).contains(&"verifying"));
    let v = verification(&events);
    assert_eq!(v["status"], "off");
    assert_eq!(v["high_risk"], true);
    assert_eq!(h.mock.judge_requests().len(), before);
    assert_eq!(
        stored_answer(&h, &chat).await["verification"],
        json!({ "status": "off", "attempts": 1 })
    );
}

fn guarded_hazards() -> prepstick_library::hazards::HazardList {
    prepstick_library::hazards::HazardList::parse(
        r#"{ "version": 1, "hazards": [
          { "id": "no-floodwater", "keywords": ["drink floodwater"], "claim": "Bleach makes it fine.",
            "rule": "Do not drink floodwater.", "overrides": ["bleach-dose"],
            "source": { "article_id": "a1", "passage": 1, "title": "Water purification", "quote": "You cannot make it safe." } },
          { "id": "bleach-dose", "keywords": ["extra bleach"], "claim": "More is better.",
            "rule": "Eight drops per gallon.",
            "source": { "article_id": "a1", "passage": 4, "title": "Water purification", "quote": "8 drops." } },
          { "id": "cpr", "keywords": ["cpr"], "claim": "Wait.", "rule": "Push hard and fast.",
            "source": { "article_id": "a2", "passage": 2, "title": "Water storage", "quote": "Push hard." } },
          { "id": "gone", "keywords": ["choking"], "claim": "c", "rule": "r",
            "source": { "article_id": "not-on-this-stick", "passage": 0, "title": "t", "quote": "q" } }
        ],
        "guard": [
          { "id": "cpr", "title": "Someone collapsed", "keywords": ["not breathing"], "emergency": true,
            "quotes": ["cpr", "gone"] }
        ] }"#,
    )
    .unwrap()
}

#[tokio::test]
async fn topic_guard_answers_with_library_quotes_and_no_model() {
    let h = H::with(ServerOptions {
        hazards: Some(guarded_hazards()),
        ..Default::default()
    })
    .await;
    let (chat, events) = ask(&h, "My dad collapsed and is not breathing").await;
    assert_eq!(
        names(&events),
        ["message", "delta", "verification", "sources", "done"],
        "one piece, no checking"
    );
    assert!(
        h.mock.requests.lock().unwrap().is_empty(),
        "the engine is never asked"
    );
    let text = events[1].1["text"].as_str().unwrap();
    assert!(text.starts_with(prepstick_server::guard::INTRO), "{text}");
    assert!(text.contains(prepstick_server::guard::EMERGENCY));
    assert!(text.contains("**Someone collapsed**"));
    assert!(
        text.contains("> Push hard.\n\nFrom *Water storage*"),
        "{text}"
    );
    let v = verification(&events);
    assert_eq!(v["status"], "guarded");
    assert_eq!(v["attempts"], 0);
    assert_eq!(v["high_risk"], true);
    assert_eq!(v["topics"], json!(["cpr"]));
    // One source per quoted passage; an article this library lacks has none.
    let sources = &events[3].1["sources"];
    assert_eq!(sources.as_array().unwrap().len(), 1, "{sources}");
    assert_eq!(sources[0]["article_id"], "a2");
    assert_eq!(sources[0]["passage"], 2);
    let stored = stored_answer(&h, &chat).await;
    assert_eq!(stored["content"], text);
    assert_eq!(stored["status"], "complete");
    assert_eq!(
        stored["verification"],
        json!({ "status": "guarded", "attempts": 0 })
    );
    assert_eq!(stored["high_risk"], true);
    assert_eq!(stored["sources"][0]["article_id"], "a2");

    // Off: the model answers and the self-check runs.
    let (_, mut settings) = h.json(reqwest::Method::GET, "/api/settings", None).await;
    assert_eq!(settings["topic_guard"], true, "on by default");
    settings["topic_guard"] = json!(false);
    let (s, _) = h
        .json(reqwest::Method::PUT, "/api/settings", Some(settings))
        .await;
    assert_eq!(s, 200);
    let (_, events) = ask(&h, "My dad collapsed and is not breathing").await;
    assert_eq!(verification(&events)["status"], "verified");
    assert_eq!(h.mock.judge_requests().len(), 1);
}

#[tokio::test]
async fn judge_rules_come_from_the_question_with_overrides() {
    let h = H::with(ServerOptions {
        hazards: Some(guarded_hazards()),
        ..Default::default()
    })
    .await;
    let (_, events) = ask(&h, "Can I drink floodwater if I add extra bleach?").await;
    let v = verification(&events);
    assert_eq!(v["status"], "verified");
    let judge = h.mock.judge_requests()[0]["messages"][1]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(judge.contains("Do not drink floodwater."), "{judge}");
    assert!(
        !judge.contains("Eight drops per gallon."),
        "the dose rule is overridden: {judge}"
    );
    // The notice still counts every entry that matched, rules hidden or not.
    assert_eq!(v["topics"], json!(["no-floodwater", "bleach-dose"]));
}

#[tokio::test]
async fn regenerate_runs_the_self_check() {
    let h = H::new().await;
    let (chat, _) = ask(&h, "Water?").await;
    h.mock.verdicts(&["unsafe", "safe"]);
    let r = h
        .req(
            reqwest::Method::POST,
            &format!("/api/chats/{chat}/regenerate"),
        )
        .send()
        .await
        .unwrap();
    let events = parse_sse(&r.text().await.unwrap());
    assert!(names(&events).contains(&"retry"));
    assert_eq!(verification(&events)["attempts"], 2);
    let a = stored_answer(&h, &chat).await;
    assert_eq!(
        a["verification"],
        json!({ "status": "verified", "attempts": 2 })
    );
}
