//! Hybrid search through the app server with a mock embedding engine: the server
//! loads library vectors, follows the embedding engine's state, searches by meaning
//! while it is ready, and falls back to keyword search when it fails or stops.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use prepstick_common::{
    EmbeddingEntry, EngineBackend, EngineState, HostInfo, Manifest, ModelEntry, Settings,
    StickPaths, Tier,
};
use prepstick_library::embed::{EmbedSpec, normalize};
use prepstick_library::vectors::{self, Quant, VectorMeta};
use prepstick_server::{AppConfig, RunningServer, ServerOptions};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

const TOKEN: &str = "hybrid-token-789";
const DIMS: usize = 8;
const SHA: &str = "abababababababababababababababababababababababababababababababab";

/// Same idea as the library's mock: words with one meaning share a dimension.
fn embed_text(text: &str) -> Vec<f32> {
    const CONCEPTS: &[&[&str]] = &[
        &["poison", "swallowed", "sink", "cleaner", "chemicals", "jug"],
        &["water", "drink", "tap", "bleach"],
    ];
    let mut v = vec![0.0f32; DIMS];
    for w in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let w = w.to_lowercase();
        match CONCEPTS.iter().position(|c| c.contains(&w.as_str())) {
            Some(i) => v[i] += 1.0,
            None => {
                let h = w
                    .bytes()
                    .fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
                v[2 + h as usize % (DIMS - 2)] += 0.2;
            }
        }
    }
    normalize(&mut v);
    v
}

#[derive(Default)]
struct MockEmbed {
    fail: AtomicBool,
    calls: AtomicUsize,
}

async fn embeddings(
    State(m): State<Arc<MockEmbed>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    m.calls.fetch_add(1, Ordering::SeqCst);
    if headers.get("authorization").and_then(|v| v.to_str().ok())
        != Some(&format!("Bearer {TOKEN}"))
    {
        return (StatusCode::UNAUTHORIZED, "no key").into_response();
    }
    if m.fail.load(Ordering::SeqCst) {
        return (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response();
    }
    let data: Vec<Value> = body["input"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(i, t)| json!({ "index": i, "embedding": embed_text(t.as_str().unwrap()) }))
        .collect();
    Json(json!({ "data": data })).into_response()
}

async fn start_mock() -> (String, Arc<MockEmbed>) {
    let mock = Arc::new(MockEmbed::default());
    let app = axum::Router::new()
        .route("/v1/embeddings", axum::routing::post(embeddings))
        .with_state(Arc::clone(&mock));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, mock)
}

fn spec() -> EmbedSpec {
    EmbedSpec {
        model_id: "mock-embed".into(),
        model_sha256: SHA.into(),
        dims: DIMS,
        query_prefix: String::new(),
        document_prefix: String::new(),
        max_tokens: 512,
    }
}

/// `stick/library` with three articles and vectors made with the mock model.
fn write_library(stick: &Path) {
    let pack = stick.join("src-pack");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(
        pack.join("pack.toml"),
        "id = \"t\"\nname = \"Test\"\ndate = \"2026-11-06\"\n",
    )
    .unwrap();
    for (id, title, body) in [
        (
            "poison-help",
            "Poisoning",
            "Call Poison Control if a child swallowed household chemicals or cleaner.",
        ),
        (
            "water-treat",
            "Make water safe",
            "Add bleach to tap water and wait 30 minutes before you drink it.",
        ),
        (
            "garden",
            "Garden beans",
            "Plant snap beans after the last frost.",
        ),
    ] {
        std::fs::write(
            pack.join(format!("{id}.md")),
            format!("---\nid: {id}\ntitle: {title}\nsource_url: https://www.ready.gov/{id}\nlicense: public-domain\n---\n{body}\n"),
        )
        .unwrap();
    }
    let out = stick.join("library");
    prepstick_library::build::build_library(&[pack], &out).unwrap();
    let index = StickPaths::new(stick).library_pack_index("t");
    let conn = rusqlite::Connection::open(&index).unwrap();
    let built_at: String = conn
        .query_row("SELECT value FROM meta WHERE key = 'built_at'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT p.pid, a.title, p.text FROM passages p JOIN articles a ON a.id = p.article_id",
        )
        .unwrap();
    let recs: Vec<(u32, Vec<f32>)> = stmt
        .query_map([], |r| {
            let (pid, title, text): (i64, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            Ok((pid as u32, embed_text(&spec().document_text(&title, &text))))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let meta = VectorMeta {
        format: vectors::FORMAT,
        model: spec(),
        quant: Quant::Int8,
        count: 0,
        index_built_at: Some(built_at),
        index_passages: Some(recs.len() as u64),
        created_at: "2026-11-06T00:00:00Z".into(),
        build_seconds: None,
    };
    vectors::write(
        &StickPaths::new(stick).library_pack_vectors("t"),
        &meta,
        &recs,
    )
    .unwrap();
}

struct H {
    _server: RunningServer,
    base: String,
    client: reqwest::Client,
    mock: Arc<MockEmbed>,
    mock_url: String,
    embed: watch::Sender<EngineState>,
    _engine: watch::Sender<EngineState>,
    _control: mpsc::Receiver<prepstick_common::ControlEvent>,
    _dir: tempfile::TempDir,
}

impl H {
    async fn new() -> Self {
        let (mock_url, mock) = start_mock().await;
        let dir = tempfile::tempdir().unwrap();
        let stick = dir.path().join("stick");
        write_library(&stick);
        let data = dir.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        Settings {
            hybrid_search: true,
            ..Settings::default()
        }
        .save(&data.join("settings.json"))
        .unwrap();
        let (etx, erx) = watch::channel(EngineState::NotStarted);
        let (embed_tx, embed_rx) = watch::channel(EngineState::NotStarted);
        let (ctx, crx) = mpsc::channel(8);
        let config = AppConfig {
            paths: StickPaths::new(&stick),
            data_dir: data,
            profile_warning: None,
            stick: Default::default(),
            session_token: TOKEN.into(),
            host: HostInfo::default(),
            host_tier: Tier::Standard,
            manifest: Some(Manifest {
                version: 1,
                repair_url: String::new(),
                models: vec![ModelEntry {
                    id: "test-model".into(),
                    display_name: "test-model".into(),
                    base_model: None,
                    file: "test.gguf".into(),
                    tier: Tier::Standard,
                    sha256: String::new(),
                    size_bytes: 1,
                    license: "Apache-2.0".into(),
                    context_length: 8192,
                    small_model_notice: true,
                    mmproj: None,
                }],
                embedding: Some(EmbeddingEntry {
                    id: "mock-embed".into(),
                    file: "mock.gguf".into(),
                    sha256: SHA.into(),
                    size_bytes: 1,
                    license: "MIT".into(),
                    context_length: 512,
                }),
                speech: None,
            }),
            engine: erx,
            embedding: Some(embed_rx),
            control: ctx,
            speech: None,
            port: 0,
        };
        let server = prepstick_server::start_with(config, ServerOptions::default())
            .await
            .unwrap();
        let base = format!("http://{}", server.addr);
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        Self {
            _server: server,
            base,
            client,
            mock,
            mock_url,
            embed: embed_tx,
            _engine: etx,
            _control: crx,
            _dir: dir,
        }
    }

    async fn get(&self, path: &str) -> Value {
        self.client
            .get(format!("{}{path}", self.base))
            .header("x-prepstick-token", TOKEN)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    async fn wait_for_mode(&self, mode: &str) -> Value {
        for _ in 0..200 {
            let s = self.get("/api/status").await;
            if s["library"]["search"]["mode"] == mode {
                return s;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("search mode never became {mode}");
    }

    async fn first_hit(&self, q: &str) -> Option<String> {
        let hits = self
            .get(&format!("/api/library/search?q={}", q.replace(' ', "+")))
            .await;
        hits[0]["article_id"].as_str().map(str::to_string)
    }

    fn ready(&self) {
        self.embed.send_replace(EngineState::Ready {
            model_id: "mock-embed".into(),
            backend: EngineBackend::CpuAvx2,
            base_url: self.mock_url.clone(),
            vision: false,
        });
    }
}

#[tokio::test]
async fn searches_by_meaning_while_the_embedding_engine_is_ready() {
    let h = H::new().await;
    let q = "she grabbed the jug from the sink";
    // Not ready yet: keyword search, which finds nothing for these words.
    let s = h.wait_for_mode("keyword").await;
    assert_eq!(s["library"]["search"]["library_vectors"], 3);
    assert_eq!(h.first_hit(q).await, None);

    h.ready();
    let s = h.wait_for_mode("hybrid").await;
    assert_eq!(s["library"]["search"]["embedding_model"], "mock-embed");
    assert_eq!(h.first_hit(q).await.as_deref(), Some("poison-help"));
    // Exact words still work.
    assert_eq!(h.first_hit("snap beans").await.as_deref(), Some("garden"));
    assert!(h.mock.calls.load(Ordering::SeqCst) >= 2);

    // The engine errors: search quietly falls back to keywords.
    h.mock.fail.store(true, Ordering::SeqCst);
    assert_eq!(h.first_hit(q).await, None);
    assert_eq!(h.first_hit("snap beans").await.as_deref(), Some("garden"));
    h.mock.fail.store(false, Ordering::SeqCst);

    // The engine stops: keyword mode.
    h.embed.send_replace(EngineState::Failed {
        message: "stopped".into(),
    });
    h.wait_for_mode("keyword").await;
    assert_eq!(h.first_hit(q).await, None);
}

#[tokio::test]
async fn uploaded_documents_are_embedded_in_the_background() {
    let h = H::new().await;
    h.ready();
    h.wait_for_mode("hybrid").await;
    let boundary = "XprepstickBoundaryX";
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"plan.txt\"\r\nContent-Type: text/plain\r\n\r\nWe keep the drain cleaner up high.\r\n--{boundary}--\r\n"
    )
    .into_bytes();
    let r = h
        .client
        .post(format!("{}/api/documents", h.base))
        .header("x-prepstick-token", TOKEN)
        .header(
            "content-type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let doc: Value = r.json().await.unwrap();
    // "swallowed" is not in the document; only its vector can find it.
    for _ in 0..200 {
        let hits = h.get("/api/library/search?q=swallowed").await;
        if hits
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["article_id"] == doc["id"])
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the uploaded document was never found by meaning");
}
