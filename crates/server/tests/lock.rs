//! Passphrase lock end to end: data sealed on disk, restart, wrong passphrase, change,
//! remove, auto-lock. Uses cheap Argon2 parameters (`TEST_KDF`) and a small mock engine.

use std::path::{Path, PathBuf};
use std::time::Duration;

use prepstick_common::{
    ControlEvent, EngineBackend, EngineState, HostInfo, Manifest, StickPaths, Tier,
};
use prepstick_server::{AppConfig, RunningServer, ServerOptions, TEST_KDF};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

const TOKEN: &str = "lock-test-token";
const PASS: &str = "river stone lantern";

/// Words that only appear in what the user wrote, the answer, and the pins.
const SECRETS: &[&str] = &[
    "Zebracreek",
    "Quillfeather",
    "Ostrowski",
    "blue pot",
    "cabin key",
];

/// An engine that answers every question with one fixed sentence.
async fn mock_engine() -> String {
    async fn completions() -> axum::response::Response {
        use axum::response::IntoResponse;
        use axum::response::sse::{Event, Sse};
        let chunk =
            |delta: Value, finish: Option<&str>| {
                Ok::<_, std::convert::Infallible>(Event::default().data(
                json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }] })
                    .to_string(),
            ))
            };
        let events = vec![
            chunk(
                json!({ "role": "assistant", "content": "Boil Quillfeather water " }),
                None,
            ),
            chunk(json!({ "content": "for one minute." }), None),
            chunk(json!({}), Some("stop")),
            Ok(Event::default().data("[DONE]")),
        ];
        Sse::new(futures::stream::iter(events)).into_response()
    }
    let app = axum::Router::new().route("/v1/chat/completions", axum::routing::post(completions));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

struct H {
    server: Option<RunningServer>,
    base: String,
    client: reqwest::Client,
    data: PathBuf,
    _control: mpsc::Receiver<ControlEvent>,
    _engine: watch::Sender<EngineState>,
}

impl H {
    async fn start(dir: &Path, auto_lock_minute: Duration) -> Self {
        let (etx, erx) = watch::channel(EngineState::Ready {
            model_id: "m".into(),
            backend: EngineBackend::CpuAvx2,
            base_url: mock_engine().await,
            vision: false,
        });
        let (ctx, crx) = mpsc::channel(8);
        let data = dir.join("data");
        let config = AppConfig {
            paths: StickPaths::new(dir.join("stick")),
            data_dir: data.clone(),
            profile_warning: None,
            stick: Default::default(),
            session_token: TOKEN.into(),
            host: HostInfo::default(),
            host_tier: Tier::Standard,
            manifest: Some(Manifest {
                version: 1,
                repair_url: String::new(),
                models: vec![],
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
            lock_kdf: TEST_KDF,
            auto_lock_minute,
            ..Default::default()
        };
        let server = prepstick_server::start_with(config, options).await.unwrap();
        let base = format!("http://{}", server.addr);
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        Self {
            server: Some(server),
            base,
            client,
            data,
            _control: crx,
            _engine: etx,
        }
    }

    async fn new(dir: &Path) -> Self {
        Self::start(dir, Duration::from_secs(60)).await
    }

    async fn stop(mut self) {
        self.server.take().unwrap().shutdown().await.unwrap();
    }

    async fn json(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut r = self
            .client
            .request(method, format!("{}{path}", self.base))
            .header("X-Prepstick-Token", TOKEN);
        if let Some(b) = body {
            r = r.json(&b);
        }
        let resp = r.send().await.unwrap();
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn ok(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let (s, v) = self.json(method.clone(), path, body).await;
        assert!((200..300).contains(&s), "{method} {path}: {s} {v}");
        v
    }

    /// One chat with a question and an answer, a note, a pin, and the "I'm here" spot.
    async fn fill(&self) -> String {
        // The mock engine cannot judge; the self-check is not what this tests.
        let mut settings = self.ok(Method::GET, "/api/settings", None).await;
        settings["self_check"] = json!(false);
        self.ok(Method::PUT, "/api/settings", Some(settings)).await;
        let chat = self.ok(Method::POST, "/api/chats", Some(json!({}))).await;
        let id = chat["id"].as_str().unwrap().to_string();
        let resp = self
            .client
            .post(format!("{}/api/chats/{id}/messages", self.base))
            .header("X-Prepstick-Token", TOKEN)
            .json(&json!({ "content": "How long should I boil water from Zebracreek?" }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let body = resp.text().await.unwrap();
        assert!(body.contains("event: done"), "{body}");
        self.ok(
            Method::POST,
            "/api/notes",
            Some(json!({ "title": "Ostrowski meeting point", "body": "cabin key under the blue pot" })),
        )
        .await;
        self.ok(
            Method::POST,
            "/api/maps/pins",
            Some(json!({ "name": "Ostrowski house", "note": "blue pot", "lat": 35.6, "lon": -82.55 })),
        )
        .await;
        self.ok(
            Method::PUT,
            "/api/maps/here",
            Some(json!({ "lat": 35.59, "lon": -82.56 })),
        )
        .await;
        id
    }

    /// Everything `fill` wrote reads back through the API.
    async fn check_readable(&self, chat: &str) {
        let chats = self.ok(Method::GET, "/api/chats", None).await;
        assert_eq!(
            chats[0]["title"],
            "How long should I boil water from Zebracreek?"
        );
        let msgs = self
            .ok(Method::GET, &format!("/api/chats/{chat}/messages"), None)
            .await;
        assert_eq!(
            msgs[0]["content"],
            "How long should I boil water from Zebracreek?"
        );
        assert_eq!(
            msgs[1]["content"],
            "Boil Quillfeather water for one minute."
        );
        assert_eq!(msgs[1]["status"], "complete");
        let notes = self.ok(Method::GET, "/api/notes?q=ostrowski", None).await;
        assert_eq!(notes.as_array().unwrap().len(), 1);
        let id = notes[0]["id"].as_str().unwrap();
        let note = self
            .ok(Method::GET, &format!("/api/notes/{id}"), None)
            .await;
        assert_eq!(note["body"], "cabin key under the blue pot");
        let pins = self.ok(Method::GET, "/api/maps/pins", None).await;
        assert_eq!(pins["pins"][0]["name"], "Ostrowski house");
        assert_eq!(pins["here"]["lat"], 35.59);
    }

    async fn lock_status(&self) -> Value {
        self.ok(Method::GET, "/api/status", None).await["lock"].clone()
    }
}

/// Raw bytes of the chat database, its WAL, and the pins file.
fn disk_bytes(data: &Path) -> Vec<u8> {
    let mut all = Vec::new();
    for f in ["prepstick.sqlite", "prepstick.sqlite-wal", "pins.json"] {
        if let Ok(b) = std::fs::read(data.join(f)) {
            all.extend(b);
        }
    }
    all
}

fn on_disk(data: &Path, word: &str) -> bool {
    disk_bytes(data)
        .windows(word.len())
        .any(|w| w == word.as_bytes())
}

/// Every sealable column, read with a separate SQLite connection (like someone with the
/// stick and the sqlite3 tool).
fn stored_fields(data: &Path) -> Vec<String> {
    let c = rusqlite::Connection::open_with_flags(
        data.join("prepstick.sqlite"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let mut out = Vec::new();
    for sql in [
        "SELECT title FROM chats",
        "SELECT content FROM messages",
        "SELECT sources FROM messages",
        "SELECT places FROM messages",
        "SELECT title FROM notes",
        "SELECT body FROM notes",
    ] {
        let mut st = c.prepare(sql).unwrap();
        let rows = st.query_map([], |r| r.get::<_, String>(0)).unwrap();
        out.extend(rows.map(Result::unwrap));
    }
    out
}

#[tokio::test]
async fn setting_a_passphrase_seals_existing_data_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let h = H::new(dir.path()).await;
    let chat = h.fill().await;
    // Before: plain text on disk.
    assert!(SECRETS.iter().any(|w| on_disk(&h.data, w)));
    assert_eq!(
        h.lock_status().await,
        json!({ "enabled": false, "locked": false })
    );

    let st = h
        .ok(
            Method::POST,
            "/api/lock/setup",
            Some(json!({ "passphrase": PASS, "auto_lock_minutes": 15 })),
        )
        .await;
    assert_eq!(st["enabled"], true);
    assert_eq!(st["locked"], false);
    assert_eq!(st["auto_lock_minutes"], 15);

    // Still readable through the API while unlocked.
    h.check_readable(&chat).await;
    // Nothing readable on disk: not in the file, the WAL, or the pins file.
    for w in SECRETS {
        assert!(!on_disk(&h.data, w), "{w} is still on disk");
    }
    for f in stored_fields(&h.data) {
        assert!(f.starts_with("e1:"), "not sealed: {f}");
    }
    let pins = std::fs::read_to_string(h.data.join("pins.json")).unwrap();
    assert!(pins.starts_with("e1:"));
    assert!(
        serde_json::from_str::<Value>(&pins).is_err(),
        "a sealed pins file is not JSON, so old code cannot read it as empty"
    );

    // New writes are sealed too.
    h.ok(
        Method::POST,
        "/api/notes",
        Some(json!({ "title": "Second", "body": "Zebracreek again" })),
    )
    .await;
    assert!(!on_disk(&h.data, "Zebracreek"));

    // Setting it twice is refused.
    let (s, e) = h
        .json(
            Method::POST,
            "/api/lock/setup",
            Some(json!({ "passphrase": PASS })),
        )
        .await;
    assert_eq!((s, e["error"]["code"].as_str()), (409, Some("lock_set")));
    h.stop().await;
}

#[tokio::test]
async fn restart_is_locked_and_wrong_passphrase_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let h = H::new(dir.path()).await;
    let chat = h.fill().await;
    h.ok(
        Method::POST,
        "/api/lock/setup",
        Some(json!({ "passphrase": PASS })),
    )
    .await;
    h.stop().await;

    let h = H::new(dir.path()).await;
    assert_eq!(
        h.lock_status().await,
        json!({ "enabled": true, "locked": true })
    );
    for (m, path) in [
        (Method::GET, "/api/chats".to_string()),
        (Method::GET, format!("/api/chats/{chat}/messages")),
        (Method::POST, "/api/chats".to_string()),
        (Method::GET, "/api/notes".to_string()),
        (Method::POST, "/api/notes".to_string()),
        (Method::GET, "/api/maps/pins".to_string()),
        (Method::PUT, "/api/maps/here".to_string()),
    ] {
        let (s, e) = h.json(m.clone(), &path, Some(json!({}))).await;
        assert_eq!(
            (s, e["error"]["code"].as_str()),
            (423, Some("locked")),
            "{m} {path}"
        );
    }
    // Not sealed, so not locked.
    let (s, _) = h.json(Method::GET, "/api/settings", None).await;
    assert_eq!(s, 200);

    for wrong in ["river stone lanterN", "", "river stone lantern "] {
        let (s, e) = h
            .json(
                Method::POST,
                "/api/lock/unlock",
                Some(json!({ "passphrase": wrong })),
            )
            .await;
        assert_eq!(
            (s, e["error"]["code"].as_str()),
            (403, Some("wrong_passphrase")),
            "{wrong:?}"
        );
    }
    assert_eq!(h.lock_status().await["locked"], true);

    let st = h
        .ok(
            Method::POST,
            "/api/lock/unlock",
            Some(json!({ "passphrase": PASS })),
        )
        .await;
    assert_eq!(st["locked"], false);
    h.check_readable(&chat).await;

    // Lock now, then unlock again.
    let st = h.ok(Method::POST, "/api/lock/lock", None).await;
    assert_eq!(st["locked"], true);
    let (s, _) = h.json(Method::GET, "/api/notes", None).await;
    assert_eq!(s, 423);
    h.ok(
        Method::POST,
        "/api/lock/unlock",
        Some(json!({ "passphrase": PASS })),
    )
    .await;
    h.check_readable(&chat).await;
    h.stop().await;
}

#[tokio::test]
async fn change_passphrase_keeps_data_and_drops_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let h = H::new(dir.path()).await;
    let chat = h.fill().await;
    h.ok(
        Method::POST,
        "/api/lock/setup",
        Some(json!({ "passphrase": PASS })),
    )
    .await;
    let before = stored_fields(&h.data);

    let (s, e) = h
        .json(
            Method::POST,
            "/api/lock/change",
            Some(json!({ "passphrase": "not it at all", "new_passphrase": "new words here" })),
        )
        .await;
    assert_eq!(
        (s, e["error"]["code"].as_str()),
        (403, Some("wrong_passphrase"))
    );
    let (s, _) = h
        .json(
            Method::POST,
            "/api/lock/change",
            Some(json!({ "passphrase": PASS, "new_passphrase": "short" })),
        )
        .await;
    assert_eq!(s, 400);
    h.ok(
        Method::POST,
        "/api/lock/change",
        Some(json!({ "passphrase": PASS, "new_passphrase": "new words here" })),
    )
    .await;
    // Only the wrapped key changed; the data was not rewritten.
    assert_eq!(stored_fields(&h.data), before);
    h.stop().await;

    let h = H::new(dir.path()).await;
    let (s, _) = h
        .json(
            Method::POST,
            "/api/lock/unlock",
            Some(json!({ "passphrase": PASS })),
        )
        .await;
    assert_eq!(s, 403, "the old passphrase no longer works");
    h.ok(
        Method::POST,
        "/api/lock/unlock",
        Some(json!({ "passphrase": "new words here" })),
    )
    .await;
    h.check_readable(&chat).await;
    h.stop().await;
}

#[tokio::test]
async fn remove_passphrase_stores_plain_text_again() {
    let dir = tempfile::tempdir().unwrap();
    let h = H::new(dir.path()).await;
    let chat = h.fill().await;
    h.ok(
        Method::POST,
        "/api/lock/setup",
        Some(json!({ "passphrase": PASS })),
    )
    .await;
    let (s, _) = h
        .json(
            Method::POST,
            "/api/lock/remove",
            Some(json!({ "passphrase": "wrong wrong wrong" })),
        )
        .await;
    assert_eq!(s, 403);
    let st = h
        .ok(
            Method::POST,
            "/api/lock/remove",
            Some(json!({ "passphrase": PASS })),
        )
        .await;
    assert_eq!(st["enabled"], false);
    for f in stored_fields(&h.data) {
        assert!(!f.starts_with("e1:"), "still sealed: {f}");
    }
    let pins: Value =
        serde_json::from_str(&std::fs::read_to_string(h.data.join("pins.json")).unwrap()).unwrap();
    assert_eq!(pins["pins"][0]["name"], "Ostrowski house");
    h.check_readable(&chat).await;
    let (s, e) = h.json(Method::POST, "/api/lock/lock", None).await;
    assert_eq!((s, e["error"]["code"].as_str()), (409, Some("no_lock")));
    h.stop().await;

    // After a restart nothing is locked.
    let h = H::new(dir.path()).await;
    assert_eq!(
        h.lock_status().await,
        json!({ "enabled": false, "locked": false })
    );
    h.check_readable(&chat).await;
    h.stop().await;
}

#[tokio::test]
async fn auto_lock_after_idle_and_use_holds_it_off() {
    let dir = tempfile::tempdir().unwrap();
    // One auto-lock "minute" is 100 ms here, so 5 minutes is half a second.
    let h = H::start(dir.path(), Duration::from_millis(100)).await;
    h.ok(
        Method::POST,
        "/api/lock/setup",
        Some(json!({ "passphrase": PASS, "auto_lock_minutes": 5 })),
    )
    .await;
    // Use every 200 ms keeps it open for well past the idle time.
    for _ in 0..6 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let (s, _) = h.json(Method::GET, "/api/notes", None).await;
        assert_eq!(s, 200);
    }
    // Status polls and heartbeats are not use.
    let mut locked = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        h.json(Method::POST, "/api/heartbeat", None).await;
        if h.lock_status().await["locked"] == true {
            locked = true;
            break;
        }
    }
    assert!(locked, "auto-lock did not happen");
    let (s, _) = h.json(Method::GET, "/api/notes", None).await;
    assert_eq!(s, 423);

    // Settings: only the offered choices; never means it stays open.
    h.ok(
        Method::POST,
        "/api/lock/unlock",
        Some(json!({ "passphrase": PASS })),
    )
    .await;
    let (s, _) = h
        .json(
            Method::PUT,
            "/api/lock/settings",
            Some(json!({ "auto_lock_minutes": 7 })),
        )
        .await;
    assert_eq!(s, 400);
    let st = h
        .ok(
            Method::PUT,
            "/api/lock/settings",
            Some(json!({ "auto_lock_minutes": 0 })),
        )
        .await;
    assert_eq!(st["auto_lock_minutes"], 0);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(h.lock_status().await["locked"], false);
    h.stop().await;
}

#[tokio::test]
async fn short_passphrase_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let h = H::new(dir.path()).await;
    let (s, e) = h
        .json(
            Method::POST,
            "/api/lock/setup",
            Some(json!({ "passphrase": "1234567" })),
        )
        .await;
    assert_eq!(s, 400, "{e}");
    let (s, e) = h
        .json(
            Method::POST,
            "/api/lock/unlock",
            Some(json!({ "passphrase": PASS })),
        )
        .await;
    assert_eq!((s, e["error"]["code"].as_str()), (409, Some("no_lock")));
    h.stop().await;
}
