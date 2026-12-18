//! Phone access over Wi-Fi: the LAN listener, pairing, device tokens, and the limits on
//! phones. The "LAN" address in these tests is 127.0.0.1 on a second port; the real
//! private-address path is tested by hand (docs/manual-tests.md, "Phone access").

use std::net::Ipv4Addr;
use std::time::Duration;

use prepstick_common::{
    ControlEvent, EngineBackend, EngineState, HostInfo, Manifest, StickPaths, Tier,
};
use prepstick_server::{AppConfig, RunningServer, ServerOptions};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

const TOKEN: &str = "lan-test-token";

struct H {
    server: Option<RunningServer>,
    base: String,
    client: reqwest::Client,
    control: mpsc::Receiver<ControlEvent>,
    dir: tempfile::TempDir,
    _engine: watch::Sender<EngineState>,
}

impl H {
    async fn new() -> Self {
        Self::with(ServerOptions::default()).await
    }

    async fn with(mut options: ServerOptions) -> Self {
        Self::in_dir(tempfile::tempdir().unwrap(), &mut options).await
    }

    async fn in_dir(dir: tempfile::TempDir, options: &mut ServerOptions) -> Self {
        Self::with_engine(dir, options, "http://127.0.0.1:9".into()).await
    }

    async fn with_engine(
        dir: tempfile::TempDir,
        options: &mut ServerOptions,
        engine_url: String,
    ) -> Self {
        options.lan_port = 0;
        options.lan_addresses = Some(vec![Ipv4Addr::LOCALHOST]);
        let (etx, erx) = watch::channel(EngineState::Ready {
            model_id: "m".into(),
            backend: EngineBackend::CpuAvx2,
            base_url: engine_url,
            vision: false,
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
        let opts = std::mem::take(options);
        let server = prepstick_server::start_with(config, opts).await.unwrap();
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
            dir,
            _engine: etx,
        }
    }

    /// A loopback request from the computer (session token header).
    async fn local(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut r = self
            .client
            .request(method, format!("{}{path}", self.base))
            .header("X-Prepstick-Token", TOKEN);
        if let Some(b) = body {
            r = r.json(&b);
        }
        read(r.send().await.unwrap()).await
    }

    async fn enable(&self) -> String {
        let (s, lan) = self
            .local(Method::PUT, "/api/lan", Some(json!({ "enabled": true })))
            .await;
        assert_eq!(s, 200, "{lan}");
        lan["url"]
            .as_str()
            .unwrap()
            .trim_end_matches('/')
            .to_string()
    }

    async fn code(&self) -> String {
        let (s, lan) = self.local(Method::POST, "/api/lan/pairing", None).await;
        assert_eq!(s, 200, "{lan}");
        lan["pairing"]["code"].as_str().unwrap().to_string()
    }

    /// A phone request on the LAN listener: same-origin `Origin`, optional device cookie.
    fn phone(
        &self,
        lan: &str,
        method: Method,
        path: &str,
        cookie: Option<&str>,
    ) -> reqwest::RequestBuilder {
        let mut r = self.client.request(method.clone(), format!("{lan}{path}"));
        if method != Method::GET && method != Method::HEAD {
            r = r.header("Origin", lan);
        }
        if let Some(c) = cookie {
            r = r.header("Cookie", format!("prepstick_device={c}"));
        }
        r
    }

    async fn pair(&self, lan: &str, code: &str) -> (u16, Value, Option<String>) {
        let resp = self
            .phone(lan, Method::POST, "/api/pair", None)
            .header("User-Agent", "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0)")
            .json(&json!({ "code": code }))
            .send()
            .await
            .unwrap();
        let cookie = resp
            .headers()
            .get("set-cookie")
            .map(|v| v.to_str().unwrap().to_string());
        let (s, v) = read(resp).await;
        (s, v, cookie)
    }

    async fn paired(&self, lan: &str) -> String {
        let code = self.code().await;
        let (s, v, cookie) = self.pair(lan, &code).await;
        assert_eq!(s, 200, "{v}");
        token_from(&cookie.unwrap())
    }
}

async fn read(resp: reqwest::Response) -> (u16, Value) {
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn token_from(set_cookie: &str) -> String {
    let first = set_cookie.split(';').next().unwrap();
    first.strip_prefix("prepstick_device=").unwrap().to_string()
}

fn code_of(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or_default()
}

#[tokio::test]
async fn off_by_default_and_status_says_who_is_asking() {
    let h = H::new().await;
    let (s, lan) = h.local(Method::GET, "/api/lan", None).await;
    assert_eq!(s, 200);
    assert_eq!(lan["enabled"], false);
    assert!(lan["url"].is_null());
    assert_eq!(lan["devices"], json!([]));
    let (_, st) = h.local(Method::GET, "/api/status", None).await;
    assert_eq!(
        st["lan"],
        json!({ "enabled": false, "url": null, "client": "computer", "device": null })
    );
    // A pairing code needs phone access on.
    let (s, v) = h.local(Method::POST, "/api/lan/pairing", None).await;
    assert_eq!((s, code_of(&v)), (409, "lan_off"));
}

#[tokio::test]
async fn pairing_flow_sets_a_device_cookie() {
    let h = H::new().await;
    let lan = h.enable().await;
    assert_ne!(lan, h.base, "a separate port");

    // Unpaired: the UI files load, the API asks to pair.
    let r = h.phone(&lan, Method::GET, "/", None).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert!(r.headers().get("content-security-policy").is_some());
    let (s, v) = read(
        h.phone(&lan, Method::GET, "/api/status", None)
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!((s, code_of(&v)), (401, "pair_required"));
    // The loopback session token is not accepted on the LAN listener.
    let (s, _) = read(
        h.phone(&lan, Method::GET, "/api/chats", None)
            .header("X-Prepstick-Token", TOKEN)
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(s, 401);

    let code = h.code().await;
    assert_eq!(code.len(), 6);
    assert!(code.chars().all(|c| c.is_ascii_digit()));
    let (_, st) = h.local(Method::GET, "/api/lan", None).await;
    assert_eq!(st["pairing"]["tries_left"], 5);
    assert!(st["pairing"]["qr_svg"].as_str().unwrap().contains("<svg"));
    let (_, brief) = h.local(Method::GET, "/api/status", None).await;
    assert_eq!(brief["lan"]["url"].as_str().unwrap(), format!("{lan}/"));
    assert_eq!(
        st["pairing"]["url"].as_str().unwrap(),
        format!("{lan}/#/pair?code={code}")
    );

    let (s, v, cookie) = h.pair(&lan, &code).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["device"]["name"], "iPhone");
    let cookie = cookie.unwrap();
    for part in ["HttpOnly", "SameSite=Strict", "Path=/", "Max-Age=34560000"] {
        assert!(cookie.contains(part), "{cookie}");
    }
    let token = token_from(&cookie);
    assert_eq!(token.len(), 64);

    let (s, st) = read(
        h.phone(&lan, Method::GET, "/api/status", Some(&token))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(s, 200);
    assert_eq!(st["lan"]["client"], "phone");
    assert_eq!(st["lan"]["device"]["id"], v["device"]["id"]);

    // A phone can chat: create a chat (state-changing, same origin).
    let (s, chat) = read(
        h.phone(&lan, Method::POST, "/api/chats", Some(&token))
            .json(&json!({ "title": "From the phone" }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(s, 200, "{chat}");
    let (_, chats) = h.local(Method::GET, "/api/chats", None).await;
    assert_eq!(chats[0]["title"], "From the phone");

    // The code works once.
    let (s, v, _) = h.pair(&lan, &code).await;
    assert_eq!((s, code_of(&v)), (403, "code_expired"));
    let (_, st) = h.local(Method::GET, "/api/lan", None).await;
    assert_eq!(st["pairing_ended"], "paired");
    assert_eq!(st["devices"].as_array().unwrap().len(), 1);

    // The token is stored hashed.
    let file = std::fs::read_to_string(h.dir.path().join("data/devices.json")).unwrap();
    assert!(!file.contains(&token));
}

#[tokio::test]
async fn wrong_codes_use_up_the_code() {
    let h = H::new().await;
    let lan = h.enable().await;
    let code = h.code().await;
    let wrong = if code == "000000" { "111111" } else { "000000" };
    for left in (1..5).rev() {
        let (s, v, _) = h.pair(&lan, wrong).await;
        assert_eq!((s, code_of(&v)), (403, "bad_code"));
        assert!(
            v["error"]["message"]
                .as_str()
                .unwrap()
                .contains(&format!("{left} tries left"))
        );
    }
    let (s, v, _) = h.pair(&lan, wrong).await;
    assert_eq!((s, code_of(&v)), (403, "code_used_up"));
    // Now even the right code fails.
    let (s, v, _) = h.pair(&lan, &code).await;
    assert_eq!((s, code_of(&v)), (403, "code_expired"));
    let (_, st) = h.local(Method::GET, "/api/lan", None).await;
    assert!(st["pairing"].is_null());
    assert_eq!(st["pairing_ended"], "too_many_tries");
}

#[tokio::test]
async fn expired_code_is_refused() {
    let h = H::with(ServerOptions {
        pairing_code_ttl: Duration::from_millis(200),
        ..Default::default()
    })
    .await;
    let lan = h.enable().await;
    let code = h.code().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (s, v, _) = h.pair(&lan, &code).await;
    assert_eq!((s, code_of(&v)), (403, "code_expired"));
    let (_, st) = h.local(Method::GET, "/api/lan", None).await;
    assert!(st["pairing"].is_null());
    assert_eq!(st["pairing_ended"], "expired");
}

#[tokio::test]
async fn pairing_tries_are_rate_limited() {
    let h = H::new().await;
    let lan = h.enable().await;
    // Each new code allows 5 wrong tries; the minute limit covers all codes together.
    let mut statuses = Vec::new();
    for i in 0..prepstick_server::PAIR_TRIES_PER_MINUTE + 1 {
        if i % 4 == 0 {
            h.code().await;
        }
        let (s, v, _) = h.pair(&lan, "abcdef").await;
        statuses.push((s, code_of(&v).to_string()));
    }
    assert!(statuses[..10].iter().all(|(s, _)| *s == 403));
    assert_eq!(statuses[10], (429, "too_many_attempts".to_string()));
}

#[tokio::test]
async fn host_and_origin_checks_on_the_lan_listener() {
    let h = H::new().await;
    let lan = h.enable().await;
    let token = h.paired(&lan).await;
    let port = lan.rsplit(':').next().unwrap();

    // DNS rebinding: a different Host is refused, even with a good cookie.
    let (s, v) = read(
        h.phone(&lan, Method::GET, "/api/chats", Some(&token))
            .header("Host", format!("evil.example:{port}"))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!((s, code_of(&v)), (403, "bad_host"));
    // localhost is a loopback name, not the LAN address.
    let (s, _) = read(
        h.phone(&lan, Method::GET, "/api/chats", Some(&token))
            .header("Host", format!("localhost:{port}"))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(s, 403);

    // CSRF: a state-changing request from another origin, or with no Origin.
    for origin in [Some("http://192.168.1.50"), Some("null"), None] {
        let mut r = h
            .client
            .post(format!("{lan}/api/chats"))
            .header("Cookie", format!("prepstick_device={token}"))
            .json(&json!({}));
        if let Some(o) = origin {
            r = r.header("Origin", o);
        }
        let (s, v) = read(r.send().await.unwrap()).await;
        assert_eq!((s, code_of(&v)), (403, "bad_origin"), "{origin:?}");
    }
    // Pairing from another origin is refused too (login CSRF).
    h.code().await;
    let (s, v) = read(
        h.client
            .post(format!("{lan}/api/pair"))
            .header("Origin", "http://192.168.1.50")
            .json(&json!({ "code": "123456" }))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!((s, code_of(&v)), (403, "bad_origin"));

    // No CORS headers anywhere.
    let r = h
        .phone(&lan, Method::GET, "/api/chats", Some(&token))
        .header("Origin", "http://192.168.1.50")
        .send()
        .await
        .unwrap();
    assert!(r.headers().get("access-control-allow-origin").is_none());
    let r = h
        .client
        .request(Method::OPTIONS, format!("{lan}/api/chats"))
        .header("Origin", "http://192.168.1.50")
        .header("Access-Control-Request-Method", "POST")
        .send()
        .await
        .unwrap();
    assert!(r.headers().get("access-control-allow-origin").is_none());
}

#[tokio::test]
async fn revoked_device_is_refused_at_once() {
    let h = H::new().await;
    let lan = h.enable().await;
    let token = h.paired(&lan).await;
    let (_, st) = h.local(Method::GET, "/api/lan", None).await;
    let id = st["devices"][0]["id"].as_str().unwrap().to_string();
    let (s, _) = read(
        h.phone(&lan, Method::GET, "/api/chats", Some(&token))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(s, 200);

    let (s, _) = h
        .local(Method::DELETE, &format!("/api/lan/devices/{id}"), None)
        .await;
    assert_eq!(s, 204);
    let (s, v) = read(
        h.phone(&lan, Method::GET, "/api/chats", Some(&token))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!((s, code_of(&v)), (401, "pair_required"));
    let (s, _) = h
        .local(Method::DELETE, &format!("/api/lan/devices/{id}"), None)
        .await;
    assert_eq!(s, 404);
    let file = std::fs::read_to_string(h.dir.path().join("data/devices.json")).unwrap();
    assert!(!file.contains(&id));
}

#[tokio::test]
async fn turning_off_closes_the_listener_and_pairing_survives() {
    let h = H::new().await;
    let lan = h.enable().await;
    let token = h.paired(&lan).await;
    let code = h.code().await;

    let (s, st) = h
        .local(Method::PUT, "/api/lan", Some(json!({ "enabled": false })))
        .await;
    assert_eq!(s, 200);
    assert_eq!(st["enabled"], false);
    assert!(st["pairing"].is_null(), "turning off ends the code");
    assert!(
        h.client
            .get(format!("{lan}/api/chats"))
            .send()
            .await
            .is_err(),
        "nothing listens on the LAN port"
    );

    // On again (a new port in tests): the same phone still works, the old code does not.
    let lan2 = h.enable().await;
    let (s, _) = read(
        h.phone(&lan2, Method::GET, "/api/chats", Some(&token))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(s, 200);
    let (s, v, _) = h.pair(&lan2, &code).await;
    assert_eq!((s, code_of(&v)), (403, "code_expired"));

    // Next launch: phone access is off again; the phone is still paired.
    let H { server, dir, .. } = h;
    server.unwrap().shutdown().await.unwrap();
    let h2 = H::in_dir(dir, &mut ServerOptions::default()).await;
    let (_, st) = h2.local(Method::GET, "/api/lan", None).await;
    assert_eq!(st["enabled"], false);
    assert_eq!(st["devices"].as_array().unwrap().len(), 1);
    let lan3 = h2.enable().await;
    let (s, _) = read(
        h2.phone(&lan3, Method::GET, "/api/chats", Some(&token))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(s, 200);
}

#[tokio::test]
async fn loopback_is_unaffected() {
    let h = H::new().await;
    let lan = h.enable().await;
    let token = h.paired(&lan).await;
    // The device cookie means nothing on loopback.
    let r = h
        .client
        .get(format!("{}/api/chats", h.base))
        .header("Cookie", format!("prepstick_device={token}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
    // The launcher link and session token still work.
    let r = h
        .client
        .get(format!("{}/?token={TOKEN}", h.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 303);
    let (s, _) = h.local(Method::GET, "/api/chats", None).await;
    assert_eq!(s, 200);
    // Loopback Host rules unchanged: the LAN address is not a valid Host here.
    let lan_host = lan.trim_start_matches("http://").to_string();
    let r = h
        .client
        .get(format!("{}/api/chats", h.base))
        .header("X-Prepstick-Token", TOKEN)
        .header("Host", lan_host)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 403);
    // Pairing is not offered on loopback.
    let (s, _) = h
        .local(Method::POST, "/api/pair", Some(json!({ "code": "123456" })))
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn a_phone_in_use_keeps_prep_stick_running() {
    let mut h = H::with(ServerOptions {
        heartbeat_timeout: Duration::from_millis(300),
        hidden_heartbeat_timeout: Duration::from_millis(300),
        ..Default::default()
    })
    .await;
    let lan = h.enable().await;
    let token = h.paired(&lan).await;
    let (s, _) = h.local(Method::POST, "/api/heartbeat", None).await;
    assert_eq!(s, 204);
    // The computer stops sending heartbeats; the phone keeps going.
    for _ in 0..8 {
        let r = h
            .phone(&lan, Method::POST, "/api/heartbeat", Some(&token))
            .json(&json!({ "visibility": "visible" }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 204);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        h.control.try_recv().is_err(),
        "no quit while the phone is in use"
    );
    // The phone goes quiet too: quit.
    let quit = tokio::time::timeout(Duration::from_secs(3), h.control.recv()).await;
    assert!(matches!(quit, Ok(Some(ControlEvent::Quit))));
}

#[tokio::test]
async fn phones_cannot_reach_computer_only_routes() {
    let mut h = H::new().await;
    let lan = h.enable().await;
    let token = h.paired(&lan).await;
    let (_, before) = h.local(Method::GET, "/api/settings", None).await;

    let settings = json!({ "theme": "dark", "cache_model_locally": true, "self_check": false, "hybrid_search": false, "model_id": null });
    let blocked: Vec<(Method, &str, Option<Value>)> = vec![
        (Method::POST, "/api/quit", None),
        (Method::PUT, "/api/settings", Some(settings)),
        (
            Method::POST,
            "/api/models/switch",
            Some(json!({ "model_id": "m" })),
        ),
        (Method::GET, "/api/lan", None),
        (Method::PUT, "/api/lan", Some(json!({ "enabled": false }))),
        (Method::POST, "/api/lan/pairing", None),
        (Method::DELETE, "/api/lan/pairing", None),
        (Method::DELETE, "/api/lan/devices/anything", None),
        (Method::GET, "/api/not-a-route", None),
    ];
    for (m, path, body) in blocked {
        let mut r = h.phone(&lan, m.clone(), path, Some(&token));
        if let Some(b) = body {
            r = r.json(&b);
        }
        let (s, v) = read(r.send().await.unwrap()).await;
        assert_eq!((s, code_of(&v)), (403, "computer_only"), "{m} {path}");
    }
    // Nothing happened: no quit or switch, settings unchanged, phone access still on.
    assert!(h.control.try_recv().is_err());
    let (_, after) = h.local(Method::GET, "/api/settings", None).await;
    assert_eq!(before, after);
    let (_, st) = h.local(Method::GET, "/api/lan", None).await;
    assert_eq!(st["enabled"], true);

    // Reading settings is fine (the phone shows the theme).
    let r = h.phone(&lan, Method::GET, "/api/settings", Some(&token));
    let (s, _) = read(r.send().await.unwrap()).await;
    assert_eq!(s, 200);
    // Even with the session token too, a phone cannot quit.
    let r = h
        .phone(&lan, Method::POST, "/api/quit", Some(&token))
        .header("X-Prepstick-Token", TOKEN);
    let (s, _) = read(r.send().await.unwrap()).await;
    assert_eq!(s, 403);
    assert!(h.control.try_recv().is_err());
}

/// Library originals and pictures (`/library/...`) need a paired phone, then are
/// read-only like the rest of the library.
#[tokio::test]
async fn library_files_need_a_paired_phone() {
    let h = H::new().await;
    let lan = h.enable().await;
    for path in [
        "/library/files/essentials/originals/a.pdf",
        "/library/original/usda-guide-4?p=1",
    ] {
        let r = h.phone(&lan, Method::GET, path, None);
        let (s, v) = read(r.send().await.unwrap()).await;
        assert_eq!((s, code_of(&v)), (401, "pair_required"), "{path}");
    }
    let token = h.paired(&lan).await;
    // Allowed through to the route (this test stick has no library, so: not found).
    let r = h.phone(
        &lan,
        Method::GET,
        "/library/files/essentials/originals/a.pdf",
        Some(&token),
    );
    assert_eq!(r.send().await.unwrap().status().as_u16(), 404);
}

/// An engine that sends one word of an answer and then never finishes.
async fn endless_engine() -> String {
    async fn completions() -> axum::response::Response {
        use axum::response::IntoResponse;
        use axum::response::sse::{Event, Sse};
        let first = json!({ "choices": [{ "index": 0, "delta": { "content": "Boil " }, "finish_reason": null }] });
        let stream = futures::stream::iter([Ok::<_, std::convert::Infallible>(
            Event::default().data(first.to_string()),
        )])
        .chain(futures::stream::pending());
        Sse::new(stream).into_response()
    }
    use futures::StreamExt;
    let app = axum::Router::new().route("/v1/chat/completions", axum::routing::post(completions));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

#[tokio::test]
async fn revoking_a_phone_cuts_its_answer_stream() {
    use futures::StreamExt;
    let engine = endless_engine().await;
    let dir = tempfile::tempdir().unwrap();
    let h = H::with_engine(dir, &mut ServerOptions::default(), engine).await;
    let lan = h.enable().await;
    let token = h.paired(&lan).await;
    let (_, st) = h.local(Method::GET, "/api/lan", None).await;
    let id = st["devices"][0]["id"].as_str().unwrap().to_string();

    let (s, chat) = read(
        h.phone(&lan, Method::POST, "/api/chats", Some(&token))
            .json(&json!({}))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(s, 200);
    let chat_id = chat["id"].as_str().unwrap();
    let resp = h
        .phone(
            &lan,
            Method::POST,
            &format!("/api/chats/{chat_id}/messages"),
            Some(&token),
        )
        .json(&json!({ "content": "How do I make water safe?" }))
        .timeout(Duration::from_secs(30))
        .send();
    let resp = tokio::time::timeout(Duration::from_secs(5), resp)
        .await
        .expect("stream headers")
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let mut body = resp.bytes_stream();
    // Read until the answer has started.
    let mut seen = String::new();
    let started = tokio::time::timeout(Duration::from_secs(5), async {
        while !seen.contains("event: message") {
            let Some(Ok(next)) = body.next().await else {
                break;
            };
            seen.push_str(&String::from_utf8_lossy(&next));
        }
    })
    .await;
    assert!(started.is_ok(), "no answer stream: {seen:?}");
    // The engine never finishes, so the stream stays open on its own.
    let quiet = tokio::time::timeout(Duration::from_millis(500), async {
        loop {
            match body.next().await {
                Some(Ok(_)) => continue,
                other => return other.is_none(),
            }
        }
    })
    .await;
    assert!(quiet.is_err(), "the stream ended before the revoke");

    let (s, _) = h
        .local(Method::DELETE, &format!("/api/lan/devices/{id}"), None)
        .await;
    assert_eq!(s, 204);
    // The stream ends at once instead of waiting for the engine.
    let ended = tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(chunk) = body.next().await {
            if chunk.is_err() {
                break;
            }
        }
    })
    .await;
    assert!(ended.is_ok(), "the answer stream kept going after revoke");
}

#[tokio::test]
async fn home_screen_manifest_loads_before_pairing() {
    let h = H::new().await;
    let lan = h.enable().await;
    let index = h.client.get(format!("{lan}/")).send().await.unwrap();
    let index = index.text().await.unwrap();
    if !index.contains("manifest.webmanifest") {
        eprintln!("UI not built (ui/dist); skipping");
        return;
    }
    let r = h
        .client
        .get(format!("{lan}/manifest.webmanifest"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(
        r.headers()["content-type"].to_str().unwrap(),
        "application/manifest+json"
    );
    let m: Value = r.json().await.unwrap();
    assert_eq!(m["display"], "standalone");
    assert_eq!(m["start_url"], "/");
    for icon in m["icons"].as_array().unwrap() {
        let src = icon["src"].as_str().unwrap();
        let r = h.client.get(format!("{lan}/{src}")).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 200, "{src}");
    }
    // Still no service worker in the build.
    let r = h.client.get(format!("{lan}/sw.js")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 404);
}

/// Manual check on a real network: binds this computer's real private address and holds
/// the server open so a browser or phone can pair. Run with
/// `PREPSTICK_LAN_STICK=<stick root> PREPSTICK_LAN_HOLD_SECS=600 cargo test -p
/// prepstick-server --test lan real_lan_address -- --ignored --nocapture`.
/// It prints the computer's loopback link and the LAN address.
#[tokio::test]
#[ignore]
async fn real_lan_address() {
    let stick = std::env::var("PREPSTICK_LAN_STICK").unwrap_or_else(|_| ".".into());
    let hold: u64 = std::env::var("PREPSTICK_LAN_HOLD_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(60);
    let dir = tempfile::tempdir().unwrap();
    let (_etx, erx) = watch::channel(EngineState::NoModel);
    let (ctx, _crx) = mpsc::channel(8);
    let config = AppConfig {
        paths: StickPaths::new(stick),
        data_dir: dir.path().join("data"),
        profile_warning: None,
        stick: Default::default(),
        session_token: TOKEN.into(),
        host: HostInfo::default(),
        host_tier: Tier::Standard,
        manifest: None,
        engine: erx,
        embedding: None,
        control: ctx,
        speech: None,
        port: 0,
    };
    let options = ServerOptions {
        heartbeat_timeout: Duration::from_secs(hold),
        hidden_heartbeat_timeout: Duration::from_secs(hold),
        ..Default::default()
    };
    let server = prepstick_server::start_with(config, options).await.unwrap();
    let base = format!("http://{}", server.addr);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let resp = client
        .put(format!("{base}/api/lan"))
        .header("X-Prepstick-Token", TOKEN)
        .json(&json!({ "enabled": true }))
        .send()
        .await
        .unwrap();
    let lan: Value = resp.json().await.unwrap();
    println!("COMPUTER {base}/?token={TOKEN}");
    println!("LAN {}", lan["url"].as_str().unwrap_or("(none)"));
    println!("ADDRESSES {}", lan["addresses"]);
    tokio::time::sleep(Duration::from_secs(hold)).await;
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_locked_stick_refuses_phones_and_only_the_computer_unlocks() {
    let mut options = ServerOptions {
        lock_kdf: prepstick_server::TEST_KDF,
        ..Default::default()
    };
    let h = H::in_dir(tempfile::tempdir().unwrap(), &mut options).await;
    let lan = h.enable().await;
    let token = h.paired(&lan).await;
    let (s, _) = h
        .local(
            Method::POST,
            "/api/lock/setup",
            Some(json!({ "passphrase": "phone test pass" })),
        )
        .await;
    assert_eq!(s, 200);
    // Unlocked: notes work for the phone, lock routes do not.
    let r = h
        .phone(&lan, Method::POST, "/api/notes", Some(&token))
        .json(&json!({ "title": "Rally point" }));
    let (s, _) = read(r.send().await.unwrap()).await;
    assert_eq!(s, 200);
    for (m, path) in [
        (Method::GET, "/api/lock"),
        (Method::POST, "/api/lock/lock"),
        (Method::POST, "/api/lock/unlock"),
        (Method::PUT, "/api/lock/settings"),
    ] {
        let r = h
            .phone(&lan, m.clone(), path, Some(&token))
            .json(&json!({ "passphrase": "phone test pass", "auto_lock_minutes": 0 }));
        let (s, v) = read(r.send().await.unwrap()).await;
        assert_eq!((s, code_of(&v)), (403, "computer_only"), "{m} {path}");
    }

    let (s, _) = h.local(Method::POST, "/api/lock/lock", None).await;
    assert_eq!(s, 200);
    for path in ["/api/chats", "/api/notes", "/api/maps/pins"] {
        let r = h.phone(&lan, Method::GET, path, Some(&token));
        let (s, v) = read(r.send().await.unwrap()).await;
        assert_eq!((s, code_of(&v)), (423, "locked"), "{path}");
    }
    let r = h.phone(&lan, Method::GET, "/api/status", Some(&token));
    let (s, st) = read(r.send().await.unwrap()).await;
    assert_eq!(s, 200);
    assert_eq!(st["lock"], json!({ "enabled": true, "locked": true }));

    let (s, _) = h
        .local(
            Method::POST,
            "/api/lock/unlock",
            Some(json!({ "passphrase": "phone test pass" })),
        )
        .await;
    assert_eq!(s, 200);
    let r = h.phone(&lan, Method::GET, "/api/notes", Some(&token));
    let (s, notes) = read(r.send().await.unwrap()).await;
    assert_eq!(s, 200);
    assert_eq!(notes[0]["title"], "Rally point");
}
