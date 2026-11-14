//! Maps endpoints against a running server: PMTiles range requests, region list,
//! place search, pins, and the `find_place` chat tool with a mock engine.

use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::extract::State;
use axum::response::IntoResponse;
use axum::response::sse::{Event, Sse};
use prepstick_common::{
    EngineBackend, EngineState, HostInfo, Manifest, ModelEntry, StickPaths, Tier,
};
use prepstick_maps::{GazetteerWriter, pmtiles};
use prepstick_server::{AppConfig, RunningServer, ServerOptions};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

const TOKEN: &str = "maps-token-456";

// ---------------- mock engine ----------------

#[derive(Default)]
struct Mock {
    requests: Mutex<Vec<Value>>,
}

fn chunk(delta: Value, finish: Option<&str>) -> String {
    json!({ "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }] }).to_string()
}

/// First round: call find_place. After the tool result: answer.
async fn completions(State(mock): State<Arc<Mock>>, Json(body): Json<Value>) -> impl IntoResponse {
    mock.requests.lock().unwrap().push(body.clone());
    if body.get("response_format").is_some() {
        // The answer self-check: always passes here.
        let content = json!({ "reason": "Fine.", "verdict": "safe" }).to_string();
        return Json(json!({ "choices": [{ "index": 0, "message": { "role": "assistant", "content": content } }] })).into_response();
    }
    let has_tool_result = body["messages"]
        .as_array()
        .is_some_and(|m| m.iter().any(|m| m["role"] == "tool"));
    let mut events = Vec::new();
    if !has_tool_result && body.get("tools").is_some() {
        events.push(chunk(
            json!({ "tool_calls": [{ "index": 0, "id": "call_map", "type": "function",
                "function": { "name": "find_place", "arguments": "{\"query\":\"hospital\",\"near\":\"Weaverville\"}" } }] }),
            None,
        ));
        events.push(chunk(json!({}), Some("tool_calls")));
    } else {
        events.push(chunk(
            json!({ "content": "The nearest hospital is Mission Hospital." }),
            None,
        ));
        events.push(chunk(json!({}), Some("stop")));
    }
    events.push("[DONE]".into());
    let stream = async_stream::stream! {
        for e in events {
            yield Ok::<Event, std::convert::Infallible>(Event::default().data(e));
        }
    };
    Sse::new(stream).into_response()
}

async fn start_mock() -> (String, Arc<Mock>) {
    let mock = Arc::new(Mock::default());
    let app = axum::Router::new()
        .route("/v1/chat/completions", axum::routing::post(completions))
        .with_state(Arc::clone(&mock));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, mock)
}

// ---------------- fixture ----------------

/// `stick/maps` with a basemap (header plus filler bytes) and a small gazetteer.
fn write_maps(stick: &Path) -> Vec<u8> {
    let dir = stick.join("maps");
    std::fs::create_dir_all(&dir).unwrap();
    let mut bytes = pmtiles::fake_header(1, 0, 13, [-82.9, 35.4, -82.2, 35.9]);
    bytes.extend((0..5000u32).map(|i| (i % 251) as u8));
    std::fs::write(dir.join("basemap-test.pmtiles"), &bytes).unwrap();
    std::fs::write(
        dir.join("region-test.json"),
        r#"{"name":"Test County, NC","attribution":["USGS 3DEP (public domain)"]}"#,
    )
    .unwrap();
    std::fs::write(dir.join("ATTRIBUTION.md"), "# Map data credits\n").unwrap();
    let g = GazetteerWriter::create(&dir.join("gazetteer-test.sqlite")).unwrap();
    for (name, kind, lat, lon) in [
        ("Asheville", "city", 35.5951, -82.5515),
        ("Weaverville", "town", 35.6970, -82.5607),
        ("Black Mountain", "town", 35.6179, -82.3212),
        ("Mission Hospital", "hospital", 35.5776, -82.5490),
        (
            "Charles George VA Medical Center",
            "hospital",
            35.5806,
            -82.4794,
        ),
    ] {
        g.add(name, kind, lat, lon).unwrap();
    }
    g.finish().unwrap();
    bytes
}

struct H {
    _server: RunningServer,
    base: String,
    client: reqwest::Client,
    mock: Arc<Mock>,
    dir: tempfile::TempDir,
    _engine: watch::Sender<EngineState>,
    _control: mpsc::Receiver<prepstick_common::ControlEvent>,
    tiles: Vec<u8>,
}

impl H {
    async fn new(with_maps: bool) -> Self {
        let (mock_url, mock) = start_mock().await;
        let dir = tempfile::tempdir().unwrap();
        let stick = dir.path().join("stick");
        let tiles = if with_maps {
            write_maps(&stick)
        } else {
            Vec::new()
        };
        let (etx, erx) = watch::channel(EngineState::Ready {
            model_id: "test-model".into(),
            backend: EngineBackend::CpuAvx2,
            base_url: mock_url,
        });
        let (ctx, crx) = mpsc::channel(8);
        let config = AppConfig {
            paths: StickPaths::new(&stick),
            data_dir: dir.path().join("data"),
            profile_warning: None,
            session_token: TOKEN.into(),
            host: HostInfo::default(),
            host_tier: Tier::Standard,
            manifest: Some(Manifest {
                version: 1,
                repair_url: String::new(),
                models: vec![ModelEntry {
                    id: "test-model".into(),
                    display_name: "test-model".into(),
                    file: "test.gguf".into(),
                    tier: Tier::Standard,
                    sha256: String::new(),
                    size_bytes: 1,
                    license: "Apache-2.0".into(),
                    context_length: 8192,
                    small_model_notice: true,
                }],
                embedding: None,
            }),
            engine: erx,
            embedding: None,
            control: ctx,
            port: 0,
        };
        // The real library with no bundled index: chat still offers library tools.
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
            dir,
            _engine: etx,
            _control: crx,
            tiles,
        }
    }

    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.client
            .get(format!("{}{path}", self.base))
            .header("X-Prepstick-Token", TOKEN)
    }

    async fn json(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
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
}

// ---------------- tests ----------------

#[tokio::test]
async fn pmtiles_range_requests() {
    let h = H::new(true).await;
    let len = h.tiles.len();
    let url = "/maps/basemap-test.pmtiles";

    let r = h
        .get(url)
        .header("Range", "bytes=0-126")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 206);
    assert_eq!(r.headers()["content-range"], format!("bytes 0-126/{len}"));
    assert_eq!(r.headers()["accept-ranges"], "bytes");
    assert_eq!(r.headers()["content-length"], "127");
    assert!(r.headers().get("etag").is_some());
    let body = r.bytes().await.unwrap();
    assert_eq!(&body[..], &h.tiles[..127]);
    assert_eq!(&body[..7], b"PMTiles");

    // Middle, open-ended, and suffix ranges.
    let r = h
        .get(url)
        .header("Range", "bytes=1000-1999")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 206);
    assert_eq!(&r.bytes().await.unwrap()[..], &h.tiles[1000..2000]);
    let r = h
        .get(url)
        .header("Range", format!("bytes={}-", len - 5))
        .send()
        .await
        .unwrap();
    assert_eq!(
        r.headers()["content-range"],
        format!("bytes {}-{}/{len}", len - 5, len - 1)
    );
    assert_eq!(&r.bytes().await.unwrap()[..], &h.tiles[len - 5..]);
    let r = h
        .get(url)
        .header("Range", "bytes=-10")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 206);
    assert_eq!(&r.bytes().await.unwrap()[..], &h.tiles[len - 10..]);
    // End past the file is clamped.
    let r = h
        .get(url)
        .header("Range", format!("bytes=10-{}", len + 100))
        .send()
        .await
        .unwrap();
    assert_eq!(
        r.headers()["content-range"],
        format!("bytes 10-{}/{len}", len - 1)
    );

    // Whole file without Range.
    let r = h.get(url).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.headers()["accept-ranges"], "bytes");
    assert_eq!(&r.bytes().await.unwrap()[..], &h.tiles[..]);

    // Past the end.
    let r = h
        .get(url)
        .header("Range", format!("bytes={len}-"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 416);
    assert_eq!(r.headers()["content-range"], format!("bytes */{len}"));

    // Only listed .pmtiles files, and only with the session token.
    for bad in [
        "/maps/gazetteer-test.sqlite",
        "/maps/region-test.json",
        "/maps/missing-test.pmtiles",
        "/maps/..%2Fdata%2Fpins.json",
    ] {
        assert_eq!(
            h.get(bad).send().await.unwrap().status().as_u16(),
            404,
            "{bad}"
        );
    }
    let r = h
        .client
        .get(format!("{}{url}", h.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
}

#[tokio::test]
async fn regions_status_and_place_search() {
    let h = H::new(true).await;
    let (s, v) = h.json(reqwest::Method::GET, "/api/maps", None).await;
    assert_eq!(s, 200);
    let r = &v["regions"][0];
    assert_eq!(r["id"], "test");
    assert_eq!(r["name"], "Test County, NC");
    assert_eq!(r["layers"][0]["kind"], "basemap");
    assert_eq!(r["layers"][0]["url"], "/maps/basemap-test.pmtiles");
    assert_eq!(r["layers"][0]["max_zoom"], 13);
    assert_eq!(r["gazetteer"]["place_count"], 5);
    assert_eq!(v["attribution"], "© OpenStreetMap contributors");
    assert!(v["attribution_md"].as_str().unwrap().contains("credits"));

    let (_, st) = h.json(reqwest::Method::GET, "/api/status", None).await;
    assert_eq!(st["maps"]["available"], true);
    assert_eq!(st["maps"]["regions"][0]["places"], true);

    let (s, hits) = h
        .json(reqwest::Method::GET, "/api/maps/places?q=weaver", None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(hits[0]["name"], "Weaverville");
    assert_eq!(hits[0]["kind"], "town");
    assert!(hits[0]["lat"].as_f64().is_some());
    // Sorted by distance from a point.
    let (_, hits) = h
        .json(
            reqwest::Method::GET,
            "/api/maps/places?q=hospital&lat=35.6179&lon=-82.3212",
            None,
        )
        .await;
    assert_eq!(hits[0]["name"], "Charles George VA Medical Center");
    assert!(hits[0]["distance_km"].as_f64().unwrap() > 10.0);
    let (_, hits) = h
        .json(reqwest::Method::GET, "/api/maps/places?q=%22NEAR(", None)
        .await;
    assert_eq!(hits, json!([]));
    let (_, hits) = h
        .json(reqwest::Method::GET, "/api/maps/places?q=", None)
        .await;
    assert_eq!(hits, json!([]));
}

#[tokio::test]
async fn spot_lists_nearby_and_safety_places() {
    let h = H::new(true).await;
    let (s, v) = h
        .json(
            reqwest::Method::GET,
            "/api/maps/spot?lat=35.60&lon=-82.551",
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["region"], "Test County, NC");
    assert_eq!(v["nearby"][0]["name"], "Asheville");
    assert!(v["nearby"][0]["distance_km"].as_f64().unwrap() < 1.0);
    assert_eq!(v["nearest"]["hospital"]["name"], "Mission Hospital");
    assert_eq!(v["nearest"]["hospital"]["direction"], "south");
    assert_eq!(v["nearest"]["settlement"]["name"], "Asheville");
    assert!(v["nearest"].get("shelter").is_none());
    for bad in [
        "/api/maps/spot",
        "/api/maps/spot?lat=95&lon=0",
        "/api/maps/spot?lat=x&lon=1",
    ] {
        let (s, _) = h.json(reqwest::Method::GET, bad, None).await;
        assert_eq!(s, 400, "{bad}");
    }
}

#[tokio::test]
async fn no_maps_folder() {
    let h = H::new(false).await;
    let (s, v) = h.json(reqwest::Method::GET, "/api/maps", None).await;
    assert_eq!(s, 200);
    assert_eq!(v["regions"], json!([]));
    let (_, st) = h.json(reqwest::Method::GET, "/api/status", None).await;
    assert_eq!(st["maps"]["available"], false);
    assert_eq!(
        h.get("/maps/basemap-test.pmtiles")
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        404
    );
    // Chat offers no find_place without a gazetteer.
    let (_, chat) = h
        .json(reqwest::Method::POST, "/api/chats", Some(json!({})))
        .await;
    let id = chat["id"].as_str().unwrap();
    let r = h
        .client
        .post(format!("{}/api/chats/{id}/messages", h.base))
        .header("X-Prepstick-Token", TOKEN)
        .json(&json!({ "content": "hi" }))
        .send()
        .await
        .unwrap();
    r.text().await.unwrap();
    let reqs = h.mock.requests.lock().unwrap();
    let names: Vec<String> = reqs[0]["tools"]
        .as_array()
        .map(|t| {
            t.iter()
                .map(|t| t["function"]["name"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert!(!names.contains(&"find_place".to_string()), "{names:?}");
}

#[tokio::test]
async fn pins_crud_and_here() {
    let h = H::new(true).await;
    let (s, v) = h.json(reqwest::Method::GET, "/api/maps/pins", None).await;
    assert_eq!(s, 200);
    assert_eq!(v["pins"], json!([]));
    assert_eq!(v["here"], Value::Null);

    let (s, pin) = h
        .json(
            reqwest::Method::POST,
            "/api/maps/pins",
            Some(json!({ "name": "Camp", "lat": 35.6, "lon": -82.5 })),
        )
        .await;
    assert_eq!(s, 200);
    let id = pin["id"].as_str().unwrap().to_string();
    assert_eq!(pin["name"], "Camp");
    let (s, _) = h
        .json(
            reqwest::Method::POST,
            "/api/maps/pins",
            Some(json!({ "lat": 95.0, "lon": 0.0 })),
        )
        .await;
    assert_eq!(s, 400);
    // Far outside every installed region (Paris): refused with the JSON error.
    let (s, e) = h
        .json(
            reqwest::Method::POST,
            "/api/maps/pins",
            Some(json!({ "name": "Far", "lat": 48.85, "lon": 2.35 })),
        )
        .await;
    assert_eq!(s, 400);
    assert_eq!(e["error"]["code"], "bad_request");
    let (s, _) = h
        .json(
            reqwest::Method::PUT,
            "/api/maps/here",
            Some(json!({ "lat": 48.85, "lon": 2.35 })),
        )
        .await;
    assert_eq!(s, 400);
    let (s, e) = h
        .json(reqwest::Method::GET, "/api/maps/places?q=x&limit=-5", None)
        .await;
    assert_eq!(s, 400);
    assert_eq!(e["error"]["code"], "bad_request");

    let (s, pin) = h
        .json(
            reqwest::Method::PATCH,
            &format!("/api/maps/pins/{id}"),
            Some(json!({ "note": "Water nearby" })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(pin["note"], "Water nearby");
    let (s, _) = h
        .json(
            reqwest::Method::PATCH,
            "/api/maps/pins/nope",
            Some(json!({ "name": "x" })),
        )
        .await;
    assert_eq!(s, 404);

    let (s, here) = h
        .json(
            reqwest::Method::PUT,
            "/api/maps/here",
            Some(json!({ "lat": 35.61, "lon": -82.32 })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(here["lat"], 35.61);

    // Saved on disk in data/pins.json.
    let on_disk: Value =
        serde_json::from_slice(&std::fs::read(h.dir.path().join("data/pins.json")).unwrap())
            .unwrap();
    assert_eq!(on_disk["pins"][0]["id"], id.as_str());
    assert_eq!(on_disk["here"]["lon"], -82.32);

    let (s, _) = h
        .json(
            reqwest::Method::DELETE,
            &format!("/api/maps/pins/{id}"),
            None,
        )
        .await;
    assert_eq!(s, 204);
    let (s, _) = h
        .json(
            reqwest::Method::DELETE,
            &format!("/api/maps/pins/{id}"),
            None,
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = h
        .json(reqwest::Method::DELETE, "/api/maps/here", None)
        .await;
    assert_eq!(s, 204);
    let (_, v) = h.json(reqwest::Method::GET, "/api/maps/pins", None).await;
    assert_eq!(v["pins"], json!([]));
    assert_eq!(v["here"], Value::Null);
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

#[tokio::test]
async fn chat_find_place_sends_show_place() {
    let h = H::new(true).await;
    let (_, chat) = h
        .json(reqwest::Method::POST, "/api/chats", Some(json!({})))
        .await;
    let id = chat["id"].as_str().unwrap();
    let r = h
        .client
        .post(format!("{}/api/chats/{id}/messages", h.base))
        .header("X-Prepstick-Token", TOKEN)
        .json(&json!({ "content": "Where is the nearest hospital to Weaverville?" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let events = parse_sse(&r.text().await.unwrap());
    let names: Vec<&str> = events.iter().map(|(n, _)| n.as_str()).collect();

    let tool = events
        .iter()
        .find(|(n, _)| n == "tool")
        .expect("tool event");
    assert_eq!(tool.1["name"], "find_place");
    assert_eq!(
        tool.1["label"],
        "Finding “hospital” near Weaverville on the map"
    );
    let show = events
        .iter()
        .find(|(n, _)| n == "show_place")
        .unwrap_or_else(|| panic!("no show_place in {names:?}"));
    assert_eq!(show.1["name"], "Mission Hospital");
    assert_eq!(show.1["kind"], "hospital");
    assert!((show.1["lat"].as_f64().unwrap() - 35.5776).abs() < 1e-6);
    assert!(show.1["zoom"].as_f64().is_some());
    assert_eq!(names.last(), Some(&"done"));

    // The place is saved with the answer, so it is there after a reload.
    let (s, msgs) = h
        .json(
            reqwest::Method::GET,
            &format!("/api/chats/{id}/messages"),
            None,
        )
        .await;
    assert_eq!(s, 200);
    let answer = msgs.as_array().unwrap().last().unwrap();
    assert_eq!(answer["role"], "assistant");
    assert_eq!(answer["places"][0]["name"], "Mission Hospital");
    assert_eq!(answer["places"].as_array().unwrap().len(), 1);
    assert_eq!(msgs[0]["places"], json!([]));

    let reqs = h.mock.requests.lock().unwrap();
    // Tool definitions include find_place next to the library tools, and the system
    // prompt mentions the map.
    let tool_names: Vec<&str> = reqs[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    assert!(tool_names.contains(&"find_place"), "{tool_names:?}");
    assert!(tool_names.contains(&"search_library"), "{tool_names:?}");
    assert!(
        reqs[0]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("Test County, NC")
    );
    // The model got the place list with distances.
    let tool_msg = reqs[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .unwrap();
    let content = tool_msg["content"].as_str().unwrap();
    assert!(content.contains("Mission Hospital"), "{content}");
    assert!(content.contains("nearest to Weaverville"), "{content}");
    assert!(content.contains("km"), "{content}");
}
