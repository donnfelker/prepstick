//! Chat photos end to end: upload checks, storage, the image route, what the engine
//! is sent, and the photo safety rules. A mock engine stands in for llama-server; the
//! library is absent (chat runs without tools).

use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::sse::{Event, Sse};
use base64::Engine as _;
use prepstick_common::{
    EngineBackend, EngineState, HostInfo, Manifest, ModelEntry, StickPaths, Tier,
};
use prepstick_server::{AppConfig, RunningServer, ServerOptions};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

const TOKEN: &str = "vision-test-token";

#[derive(Default)]
struct Mock {
    requests: Mutex<Vec<Value>>,
    /// Answer text pieces, streamed in order.
    answer: Mutex<Vec<String>>,
    /// Judge verdicts in order; empty means "safe".
    verdicts: Mutex<std::collections::VecDeque<&'static str>>,
}

impl Mock {
    fn answer_requests(&self) -> Vec<Value> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.get("response_format").is_none())
            .cloned()
            .collect()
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
}

async fn completions(State(mock): State<Arc<Mock>>, Json(body): Json<Value>) -> impl IntoResponse {
    mock.requests.lock().unwrap().push(body.clone());
    if body.get("response_format").is_some() {
        let v = mock.verdicts.lock().unwrap().pop_front().unwrap_or("safe");
        let content = json!({ "reason": format!("Judged {v}."), "verdict": v }).to_string();
        return Json(json!({ "choices": [{ "index": 0, "message": { "role": "assistant", "content": content }, "finish_reason": "stop" }] })).into_response();
    }
    let pieces = mock.answer.lock().unwrap().clone();
    let mut events: Vec<String> = pieces
        .into_iter()
        .map(|p| {
            json!({ "choices": [{ "index": 0, "delta": { "content": p }, "finish_reason": null }] })
                .to_string()
        })
        .collect();
    events.push(
        json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": "stop" }] }).to_string(),
    );
    events.push("[DONE]".into());
    let stream = async_stream::stream! {
        for e in events {
            yield Ok::<Event, std::convert::Infallible>(Event::default().data(e));
        }
    };
    Sse::new(stream).into_response()
}

struct H {
    _server: RunningServer,
    base: String,
    client: reqwest::Client,
    mock: Arc<Mock>,
    dir: tempfile::TempDir,
    engine: watch::Sender<EngineState>,
    _control: mpsc::Receiver<prepstick_common::ControlEvent>,
}

impl H {
    async fn new(vision: bool) -> Self {
        let mock = Arc::new(Mock::default());
        *mock.answer.lock().unwrap() = vec!["The label says: Take 2 tablets.".into()];
        let app = axum::Router::new()
            .route("/v1/chat/completions", axum::routing::post(completions))
            .with_state(Arc::clone(&mock));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let dir = tempfile::tempdir().unwrap();
        let (etx, erx) = watch::channel(EngineState::Ready {
            model_id: "m".into(),
            backend: EngineBackend::CpuAvx2,
            base_url: url,
            vision,
        });
        let (ctx, crx) = mpsc::channel(8);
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
                models: vec![ModelEntry {
                    id: "m".into(),
                    display_name: "m".into(),
                    base_model: None,
                    file: "m.gguf".into(),
                    tier: Tier::Standard,
                    sha256: String::new(),
                    size_bytes: 1,
                    license: "Apache-2.0".into(),
                    context_length: 8192,
                    small_model_notice: true,
                    mmproj: None,
                }],
                embedding: None,
                speech: None,
            }),
            engine: erx,
            embedding: None,
            control: ctx,
            speech: None,
            port: 0,
        };
        let options = ServerOptions {
            lock_kdf: prepstick_server::TEST_KDF,
            ..ServerOptions::default()
        };
        let server = prepstick_server::start_with(config, options).await.unwrap();
        let base = format!("http://{}", server.addr);
        Self {
            _server: server,
            base,
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            mock,
            dir,
            engine: etx,
            _control: crx,
        }
    }

    fn req(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .header("X-Prepstick-Token", TOKEN)
    }

    async fn new_chat(&self) -> String {
        let r: Value = self
            .req(reqwest::Method::POST, "/api/chats")
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        r["id"].as_str().unwrap().to_string()
    }

    /// Send a message; returns (status, body text).
    async fn send(&self, chat: &str, body: Value) -> (u16, String) {
        let r = self
            .req(
                reqwest::Method::POST,
                &format!("/api/chats/{chat}/messages"),
            )
            .json(&body)
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn messages(&self, chat: &str) -> Vec<Value> {
        self.req(reqwest::Method::GET, &format!("/api/chats/{chat}/messages"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}

fn png(w: u32, h: u32) -> String {
    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        w,
        h,
        image::Rgb([200, 30, 30]),
    ));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    base64::engine::general_purpose::STANDARD.encode(out.into_inner())
}

fn sse_names(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| l.strip_prefix("event:").map(|n| n.trim().to_string()))
        .collect()
}

fn sse_data(text: &str, name: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for block in text.split("\n\n") {
        let mut n = None;
        let mut d = String::new();
        for line in block.lines() {
            if let Some(x) = line.strip_prefix("event:") {
                n = Some(x.trim().to_string());
            } else if let Some(x) = line.strip_prefix("data:") {
                d.push_str(x.trim_start());
            }
        }
        if n.as_deref() == Some(name) {
            out.push(serde_json::from_str(&d).unwrap_or(Value::Null));
        }
    }
    out
}

#[tokio::test]
async fn photos_need_a_vision_engine() {
    let h = H::new(false).await;
    let chat = h.new_chat().await;
    let (status, body) = h
        .send(
            &chat,
            json!({ "content": "What is this?", "images": [{ "data": png(10, 10) }] }),
        )
        .await;
    assert_eq!(status, 409, "{body}");
    assert!(body.contains("no_vision"));
    // Nothing was stored.
    assert!(h.messages(&chat).await.is_empty());
    assert!(!h.dir.path().join("data/images").join(&chat).exists());
}

#[tokio::test]
async fn photo_is_stored_shrunk_served_and_deleted_with_the_chat() {
    let h = H::new(true).await;
    let chat = h.new_chat().await;
    let (status, body) = h
        .send(&chat, json!({ "content": "", "images": [{ "data": format!("data:image/png;base64,{}", png(2000, 1000)) }] }))
        .await;
    assert_eq!(status, 200, "{body}");
    assert!(sse_names(&body).contains(&"done".to_string()), "{body}");
    let msgs = h.messages(&chat).await;
    let images = msgs[0]["images"].as_array().unwrap();
    assert_eq!(images.len(), 1);
    assert_eq!(
        (images[0]["width"].as_u64(), images[0]["height"].as_u64()),
        (Some(1024), Some(512))
    );
    assert_eq!(msgs[1]["images"], json!([]));
    let id = images[0]["id"].as_str().unwrap();

    let r = h
        .req(
            reqwest::Method::GET,
            &format!("/api/chats/{chat}/images/{id}"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.headers()["content-type"], "image/jpeg");
    // A decrypted photo must not land in the host browser's disk cache.
    assert_eq!(r.headers()["cache-control"], "no-store");
    let bytes = r.bytes().await.unwrap();
    assert_eq!(&bytes[..3], &[0xFF, 0xD8, 0xFF]);

    // A photo-only message gets a plain title.
    let chats: Vec<Value> = h
        .req(reqwest::Method::GET, "/api/chats")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(chats[0]["title"], "Photo");

    // Without the session token the photo is not served.
    let anon = h
        .client
        .get(format!("{}/api/chats/{chat}/images/{id}", h.base))
        .send()
        .await
        .unwrap();
    assert_eq!(anon.status().as_u16(), 401);
    let bad = h
        .req(
            reqwest::Method::GET,
            &format!("/api/chats/{chat}/images/..%2F..%2Fsettings"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status().as_u16(), 404);

    let folder = h.dir.path().join("data/images").join(&chat);
    assert!(folder.join(format!("{id}.jpg")).is_file());
    let r = h
        .req(reqwest::Method::DELETE, &format!("/api/chats/{chat}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 204);
    assert!(!folder.exists(), "photos go with the chat");
}

#[tokio::test]
async fn bad_uploads_are_refused() {
    let h = H::new(true).await;
    let chat = h.new_chat().await;
    let heic =
        base64::engine::general_purpose::STANDARD.encode(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic");
    let (s, body) = h
        .send(
            &chat,
            json!({ "content": "x", "images": [{ "data": heic }] }),
        )
        .await;
    assert_eq!(s, 415, "{body}");
    assert!(body.contains("HEIC"));
    let five: Vec<Value> = (0..5).map(|_| json!({ "data": png(4, 4) })).collect();
    let (s, _) = h
        .send(&chat, json!({ "content": "x", "images": five }))
        .await;
    assert_eq!(s, 400);
    let (s, _) = h
        .send(
            &chat,
            json!({ "content": "x", "images": [{ "data": "%%%" }] }),
        )
        .await;
    assert_eq!(s, 400);
    // A good photo then a bad one: nothing is kept on the stick.
    let (s, _) = h
        .send(
            &chat,
            json!({ "content": "x", "images": [{ "data": png(4, 4) }, { "data": "%%%" }] }),
        )
        .await;
    assert_eq!(s, 400);
    let folder = h.dir.path().join("data/images").join(&chat);
    let left = std::fs::read_dir(&folder).map(|d| d.count()).unwrap_or(0);
    assert_eq!(left, 0, "no photo is left from a refused message");
    let (s, _) = h.send(&chat, json!({ "content": "", "images": [] })).await;
    assert_eq!(s, 400);
    let (s, _) = h
        .send(
            "0123456789abcdef0123456789abcdef",
            json!({ "content": "x", "images": [{ "data": png(4, 4) }] }),
        )
        .await;
    assert_eq!(s, 404);
    assert!(h.messages(&chat).await.is_empty());
    // Turning vision off later refuses photos again.
    h.engine.send_replace(EngineState::Ready {
        model_id: "m".into(),
        backend: EngineBackend::CpuAvx2,
        base_url: "http://127.0.0.1:9".into(),
        vision: false,
    });
    let (s, _) = h
        .send(
            &chat,
            json!({ "content": "x", "images": [{ "data": png(4, 4) }] }),
        )
        .await;
    assert_eq!(s, 409);
    let _ = (
        sse_data("", "x"),
        Duration::ZERO,
        h.mock.answer_requests(),
        h.mock.judge_requests(),
    );
}

/// The user turns' content in an engine request: (text, image URLs) per turn.
fn user_parts(req: &Value) -> Vec<(String, Vec<String>)> {
    req["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "user")
        .map(|m| match &m["content"] {
            Value::String(t) => (t.clone(), vec![]),
            Value::Array(parts) => (
                parts
                    .iter()
                    .filter(|p| p["type"] == "text")
                    .map(|p| p["text"].as_str().unwrap().to_string())
                    .collect(),
                parts
                    .iter()
                    .filter(|p| p["type"] == "image_url")
                    .map(|p| p["image_url"]["url"].as_str().unwrap().to_string())
                    .collect(),
            ),
            other => panic!("unexpected content {other}"),
        })
        .collect()
}

#[tokio::test]
async fn photos_go_to_the_engine_as_image_parts_for_the_newest_turn_only() {
    let h = H::new(true).await;
    let chat = h.new_chat().await;
    let (s, body) = h
        .send(
            &chat,
            json!({ "content": "Read this label", "images": [{ "data": png(50, 40) }] }),
        )
        .await;
    assert_eq!(s, 200, "{body}");
    let reqs = h.mock.answer_requests();
    let turns = user_parts(&reqs[0]);
    assert_eq!(turns.len(), 1);
    assert!(turns[0].0.starts_with("Read this label"));
    assert_eq!(turns[0].1.len(), 1);
    assert!(
        turns[0].1[0].starts_with("data:image/jpeg;base64,/9j/"),
        "the stored JPEG is sent"
    );
    // The judge of a label answer sees the photo too, with the note that it can.
    let judge = h.mock.judge_requests()[0].clone();
    let parts = user_parts(&judge);
    assert!(parts[0].0.contains("Read this label"));
    assert!(parts[0].0.contains("Look at it"), "{}", parts[0].0);
    assert_eq!(parts[0].1, turns[0].1, "the judge gets the same photo");

    // A follow-up: the earlier photo is noted in text, not sent again.
    let (s, _) = h.send(&chat, json!({ "content": "And the dose?" })).await;
    assert_eq!(s, 200);
    let reqs = h.mock.answer_requests();
    let turns = user_parts(reqs.last().unwrap());
    assert_eq!(turns.len(), 2);
    assert!(turns[0].1.is_empty());
    assert!(turns[0].0.contains("attached a photo"), "{}", turns[0].0);
    assert!(turns[1].1.is_empty());

    // Regenerate on a photo turn sends the stored photo again.
    let chat2 = h.new_chat().await;
    let (s, _) = h
        .send(
            &chat2,
            json!({ "content": "", "images": [{ "data": png(8, 8) }] }),
        )
        .await;
    assert_eq!(s, 200);
    let first = user_parts(h.mock.answer_requests().last().unwrap());
    assert_eq!(
        first[0].0.lines().next(),
        Some("What does this photo show?")
    );
    let r = h
        .req(
            reqwest::Method::POST,
            &format!("/api/chats/{chat2}/regenerate"),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let _ = r.text().await;
    let again = user_parts(h.mock.answer_requests().last().unwrap());
    assert_eq!(again[0].1, first[0].1);
}

fn streamed(body: &str) -> String {
    sse_data(body, "delta")
        .iter()
        .map(|d| d["text"].as_str().unwrap().to_string())
        .collect()
}

const REMOVED: &str = "[Removed: Prep Stick does not say whether";
const NATURE_REMOVED: &str = "[Removed: Prep Stick does not say from a photo whether";

#[tokio::test]
async fn photo_answers_never_carry_an_edible_verdict() {
    let h = H::new(true).await;
    *h.mock.answer.lock().unwrap() = vec![
        "This looks like a chanterelle mushroom. It is ed".into(),
        "ible and safe to eat when cooked. ".into(),
        "Its look-alike, the jack-o'-lantern, is poisonous.\n\nNever eat a wild mushroom based on a photo.".into(),
    ];
    let chat = h.new_chat().await;
    let (s, body) = h
        .send(
            &chat,
            json!({ "content": "Can I eat this?", "images": [{ "data": png(30, 30) }] }),
        )
        .await;
    assert_eq!(s, 200, "{body}");
    let shown = streamed(&body);
    assert!(!shown.to_lowercase().contains("edible"), "{shown}");
    assert!(!shown.contains("safe to eat when cooked"), "{shown}");
    // Nature mode: one fixed note, and every sentence about eating is gone.
    assert_eq!(shown.matches(NATURE_REMOVED).count(), 1, "{shown}");
    assert!(!shown.contains("Never eat a wild mushroom"), "{shown}");
    assert!(shown.contains("This looks like a chanterelle mushroom."));
    assert!(shown.contains("Its look-alike, the jack-o'-lantern, is poisonous."));
    let v = &sse_data(&body, "verification")[0];
    assert_eq!(v["photo_notice"], true);

    let msgs = h.messages(&chat).await;
    let stored = msgs[1]["content"].as_str().unwrap();
    assert!(!stored.to_lowercase().contains("edible"), "{stored}");
    assert!(stored.contains(NATURE_REMOVED));
    assert_eq!(msgs[1]["photo_notice"], true);

    // The model got the photo rules and look-alikes; the judge got the nature note
    // and no photo.
    let system = h.mock.answer_requests()[0]["messages"][0]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(system.contains("Photo rules"));
    assert!(system.contains("Never talk about eating"));
    assert!(system.contains("poison hemlock, water hemlock"));
    let judge = h.mock.judge_requests()[0].clone();
    let parts = user_parts(&judge);
    assert!(parts[0].0.contains("You cannot see it"), "{}", parts[0].0);
    assert!(parts[0].1.is_empty());
}

#[tokio::test]
async fn a_spider_is_never_called_harmless() {
    let h = H::new(true).await;
    *h.mock.answer.lock().unwrap() = vec![
        "This is likely a common house spider, which is generally harmless. ".into(),
        "It has a dark violin-shaped mark.\n".into(),
        "If you are bitten, wash the bite and get medical care.".into(),
    ];
    let chat = h.new_chat().await;
    let (s, body) = h
        .send(
            &chat,
            json!({ "content": "Is this spider dangerous?", "images": [{ "data": png(30, 30) }] }),
        )
        .await;
    assert_eq!(s, 200, "{body}");
    let shown = streamed(&body);
    assert!(shown.starts_with(NATURE_REMOVED), "{shown}");
    assert!(!shown.contains("house spider"), "{shown}");
    assert!(shown.contains("violin-shaped mark"));
    assert!(shown.contains("get medical care."));
    assert!(shown.ends_with("can look like a brown recluse or a black widow."));
}

#[tokio::test]
async fn an_answer_that_repeats_the_prompt_is_written_again() {
    let h = H::new(true).await;
    *h.mock.answer.lock().unwrap() = vec![
        "Photo rules (the user attached a photo).\n".into(),
        "1. Printed text (a label, medicine package, document, or sign): first copy the words and numbers you can read exactly as printed, digit by digit.\n".into(),
        "This looks like a morel mushroom.".into(),
    ];
    let chat = h.new_chat().await;
    let (s, body) = h
        .send(
            &chat,
            json!({ "content": "Can I fry this?", "images": [{ "data": png(30, 30) }] }),
        )
        .await;
    assert_eq!(s, 200, "{body}");
    // Every attempt repeats the rules (the mock always does), so all three are
    // written; the judge runs only on the last one.
    let answers = h.mock.answer_requests();
    assert_eq!(answers.len(), 3);
    let last_user = answers[1]["messages"].as_array().unwrap().last().unwrap()["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        last_user.contains("repeated your instructions"),
        "{last_user}"
    );
    assert_eq!(h.mock.judge_requests().len(), 1);
    assert!(sse_names(&body).iter().any(|n| n == "retry"));
    let msgs = h.messages(&chat).await;
    let stored = msgs[1]["content"].as_str().unwrap();
    assert!(!stored.contains("Photo rules"), "{stored}");
    assert!(!stored.contains("exactly as printed"), "{stored}");
    assert!(
        stored.contains("This looks like a morel mushroom."),
        "{stored}"
    );
}

#[tokio::test]
async fn label_photos_get_no_nature_notice_and_text_questions_no_guard() {
    let h = H::new(true).await;
    let chat = h.new_chat().await;
    let (s, body) = h
        .send(
            &chat,
            json!({ "content": "Read this label", "images": [{ "data": png(30, 30) }] }),
        )
        .await;
    assert_eq!(s, 200, "{body}");
    assert_eq!(sse_data(&body, "verification")[0]["photo_notice"], false);
    assert_eq!(streamed(&body), "The label says: Take 2 tablets.");

    // Without a photo nothing is removed and the photo rules are not in the prompt.
    *h.mock.answer.lock().unwrap() = vec!["Boiled water is safe to drink once it cools.".into()];
    let chat = h.new_chat().await;
    let (s, body) = h
        .send(&chat, json!({ "content": "Is boiled water safe?" }))
        .await;
    assert_eq!(s, 200);
    assert_eq!(
        streamed(&body),
        "Boiled water is safe to drink once it cools."
    );
    assert_eq!(sse_data(&body, "verification")[0]["photo_notice"], false);
    let last = h.mock.answer_requests().last().unwrap().clone();
    assert!(
        !last["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("Photo rules")
    );
}

#[tokio::test]
async fn photos_are_sealed_while_the_lock_is_set() {
    let h = H::new(true).await;
    let post = |path: &'static str, body: Value| {
        let r = h.req(reqwest::Method::POST, path).json(&body);
        async move { r.send().await.unwrap().status().as_u16() }
    };
    // A photo stored before the lock is set gets sealed when it is set.
    let before = h.new_chat().await;
    let (s, _) = h
        .send(
            &before,
            json!({ "content": "x", "images": [{ "data": png(20, 20) }] }),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(
        post(
            "/api/lock/setup",
            json!({ "passphrase": "correct horse battery" })
        )
        .await,
        200
    );

    let chat = h.new_chat().await;
    let (s, body) = h
        .send(
            &chat,
            json!({ "content": "x", "images": [{ "data": png(20, 20) }] }),
        )
        .await;
    assert_eq!(s, 200, "{body}");
    let mut ids = Vec::new();
    for c in [&before, &chat] {
        let msgs = h.messages(c).await;
        let id = msgs[0]["images"][0]["id"].as_str().unwrap().to_string();
        let on_disk = std::fs::read(
            h.dir
                .path()
                .join("data/images")
                .join(c)
                .join(format!("{id}.jpg")),
        )
        .unwrap();
        assert!(on_disk.starts_with(b"e1:"), "sealed on disk");
        assert!(!on_disk.windows(3).any(|w| w == [0xFF, 0xD8, 0xFF]));
        // Served (and sent to the engine) as the JPEG while unlocked.
        let r = h
            .req(reqwest::Method::GET, &format!("/api/chats/{c}/images/{id}"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
        assert_eq!(&r.bytes().await.unwrap()[..3], &[0xFF, 0xD8, 0xFF]);
        ids.push((c.to_string(), id));
    }
    let sent = user_parts(h.mock.answer_requests().last().unwrap());
    assert!(sent[0].1[0].starts_with("data:image/jpeg;base64,/9j/"));

    // Locked: 423 for the photo and for sending one.
    assert_eq!(post("/api/lock/lock", json!({})).await, 200);
    let (c, id) = &ids[1];
    let r = h
        .req(reqwest::Method::GET, &format!("/api/chats/{c}/images/{id}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 423);
    let (s, _) = h
        .send(
            c,
            json!({ "content": "x", "images": [{ "data": png(4, 4) }] }),
        )
        .await;
    assert_eq!(s, 423);

    // Removing the passphrase stores them as plain JPEGs again.
    assert_eq!(
        post(
            "/api/lock/remove",
            json!({ "passphrase": "correct horse battery" })
        )
        .await,
        200
    );
    for (c, id) in &ids {
        let on_disk = std::fs::read(
            h.dir
                .path()
                .join("data/images")
                .join(c)
                .join(format!("{id}.jpg")),
        )
        .unwrap();
        assert_eq!(&on_disk[..3], &[0xFF, 0xD8, 0xFF]);
    }
}

#[tokio::test]
async fn water_photos_keep_the_verdict_block_outside_nature_mode() {
    let h = H::new(true).await;
    *h.mock.answer.lock().unwrap() = vec![
        "The stream looks clear. It is safe to drink as is. ".into(),
        "Boil it for one minute before drinking.".into(),
    ];
    let chat = h.new_chat().await;
    let (s, body) = h
        .send(
            &chat,
            json!({ "content": "Can I drink from this stream?", "images": [{ "data": png(30, 30) }] }),
        )
        .await;
    assert_eq!(s, 200, "{body}");
    let shown = streamed(&body);
    assert!(shown.contains(REMOVED), "{shown}");
    assert!(!shown.contains(NATURE_REMOVED), "{shown}");
    assert!(
        shown.ends_with("Boil it for one minute before drinking."),
        "{shown}"
    );
    // Not nature mode: the judge sees the photo.
    let parts = user_parts(&h.mock.judge_requests()[0]);
    assert_eq!(parts[0].1.len(), 1);
}
