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

const TOKEN: &str = "maps-token-456"; // ubs:ignore[rust.security.hardcoded-secrets] test fixture, not a real credential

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
    let wants_route = body["messages"]
        .as_array()
        .and_then(|m| m.iter().rev().find(|m| m["role"] == "user"))
        .and_then(|m| m["content"].as_str())
        .is_some_and(|c| c.contains("drive"));
    if !has_tool_result && body.get("tools").is_some() {
        let (name, args) = if wants_route {
            // A start the user never named, as small models write: dropped while
            // "I'm here" is set.
            (
                "get_directions",
                "{\"to\":\"Second Street end\",\"from\":\"Asheville, NC\"}",
            )
        } else {
            (
                "find_place",
                "{\"query\":\"hospital\",\"near\":\"Weaverville\"}",
            )
        };
        events.push(chunk(
            json!({ "tool_calls": [{ "index": 0, "id": "call_map", "type": "function",
                "function": { "name": name, "arguments": args } }] }),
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
        Self::build(with_maps, |_| {}).await
    }

    /// `prepare` runs on the stick folder before the server starts.
    async fn build(with_maps: bool, prepare: impl FnOnce(&Path)) -> Self {
        let (mock_url, mock) = start_mock().await;
        let dir = tempfile::tempdir().unwrap();
        let stick = dir.path().join("stick");
        let tiles = if with_maps {
            write_maps(&stick)
        } else {
            Vec::new()
        };
        prepare(&stick);
        let (etx, erx) = watch::channel(EngineState::Ready {
            model_id: "test-model".into(),
            backend: EngineBackend::CpuAvx2,
            base_url: mock_url,
            vision: false,
        });
        let (ctx, crx) = mpsc::channel(8);
        let config = AppConfig {
            paths: StickPaths::new(&stick),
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
                embedding: None,
                speech: None,
            }),
            engine: erx,
            embedding: None,
            control: ctx,
            speech: None,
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

/// Tile responses on a kept-alive connection, as the browser makes them, do not
/// wait for the client's delayed ACK (`TCP_NODELAY`): without it each took about
/// 40 ms on Linux, whatever its size.
#[tokio::test]
async fn tiles_on_a_kept_alive_connection_are_not_held_back() {
    let h = H::new(true).await;
    let mut times = Vec::new();
    for i in 0..16u64 {
        let started = std::time::Instant::now();
        let r = h
            .get("/maps/basemap-test.pmtiles")
            .header(
                "Range",
                format!("bytes={}-{}", 200 + i * 100, 299 + i * 100),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 206);
        assert_eq!(r.bytes().await.unwrap().len(), 100);
        // The first request on a new connection is answered at once anyway.
        if i > 0 {
            times.push(started.elapsed());
        }
    }
    times.sort_unstable();
    let median = times[times.len() / 2];
    assert!(
        median < std::time::Duration::from_millis(25),
        "median {median:?} of {times:?}"
    );
}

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

/// A continent's archive is many GB: the server lists it from its header and
/// serves ranges past 4 GiB. (That opening the maps reads only the header is not
/// checked here; `examples/maps_bench.rs` shows the server's memory with the real
/// 9 GB archive.) The file is sparse (Unix file systems store only the written
/// bytes; NTFS would write all 6 GiB).
#[cfg(unix)]
#[tokio::test]
async fn ranges_past_4_gib() {
    use std::io::{Seek, SeekFrom, Write};
    const LEN: u64 = 6 << 30;
    const AT: u64 = (5 << 30) + 123;
    let marker = b"tile past 5 GiB.";
    let h = H::build(true, |stick| {
        let path = stick.join("maps").join("basemap-north-america.pmtiles");
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(&pmtiles::fake_header(1, 0, 13, [-170.0, 5.0, -11.0, 84.0]))
            .unwrap();
        f.set_len(LEN).unwrap();
        f.seek(SeekFrom::Start(AT)).unwrap();
        f.write_all(marker).unwrap();
        f.seek(SeekFrom::Start(LEN - 4)).unwrap();
        f.write_all(b"last").unwrap();
    })
    .await;
    let (_, packs) = h.json(reqwest::Method::GET, "/api/maps", None).await;
    let na = packs["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "north-america")
        .unwrap();
    assert_eq!(na["layers"][0]["size_bytes"], LEN);
    assert_eq!(na["layers"][0]["max_zoom"], 13);

    let url = "/maps/basemap-north-america.pmtiles";
    let end = AT + marker.len() as u64 - 1;
    let r = h
        .get(url)
        .header("Range", format!("bytes={AT}-{end}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 206);
    assert_eq!(
        r.headers()["content-range"],
        format!("bytes {AT}-{end}/{LEN}")
    );
    assert_eq!(r.headers()["content-length"], marker.len().to_string());
    assert_eq!(&r.bytes().await.unwrap()[..], marker);
    // The PMTiles reader in the browser starts with the first 16 KiB.
    let r = h
        .get(url)
        .header("Range", "bytes=0-16383")
        .send()
        .await
        .unwrap();
    let body = r.bytes().await.unwrap();
    assert_eq!((body.len(), &body[..7]), (16384, &b"PMTiles"[..]));
    let r = h.get(url).header("Range", "bytes=-4").send().await.unwrap();
    assert_eq!(
        r.headers()["content-range"],
        format!("bytes {}-{}/{LEN}", LEN - 4, LEN - 1)
    );
    assert_eq!(&r.bytes().await.unwrap()[..], b"last");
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
    assert_eq!(v["outside_region"], false);
    // New York, far from the test region: said so, no places listed.
    let (s, v) = h
        .json(
            reqwest::Method::GET,
            "/api/maps/spot?lat=40.7&lon=-74.0",
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["outside_region"], true);
    assert_eq!(v["nearby"], json!([]));
    assert_eq!(v["nearest"], json!({}));
    for bad in [
        "/api/maps/spot",
        "/api/maps/spot?lat=95&lon=0",
        "/api/maps/spot?lat=x&lon=1",
    ] {
        let (s, _) = h.json(reqwest::Method::GET, bad, None).await;
        assert_eq!(s, 400, "{bad}");
    }
}

/// Two streets near Asheville meeting at a corner: Main (east-west) and Second
/// (north from Main's east end).
fn write_roads(stick: &Path) {
    use prepstick_maps::roads::RoadBuilder;
    let tags = |kv: &[(&str, &str)]| -> Vec<(String, String)> {
        kv.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    let mut b = RoadBuilder::new();
    b.add_way(
        &tags(&[("highway", "residential"), ("name", "Main Street")]),
        &[(1, 35.60, -82.56), (2, 35.60, -82.55), (3, 35.60, -82.54)],
    );
    b.add_way(
        &tags(&[("highway", "residential"), ("name", "Second Street")]),
        &[(3, 35.60, -82.54), (4, 35.61, -82.54)],
    );
    let (bytes, _) = b.finish([-82.9, 35.4, -82.2, 35.9], "2026-11-14").unwrap();
    std::fs::write(stick.join("maps").join("roads-test.bin"), bytes).unwrap();
}

#[tokio::test]
async fn route_endpoint() {
    let h = H::new(true).await;
    // No road graph yet.
    let (s, v) = h
        .json(
            reqwest::Method::GET,
            "/api/maps/route?from=35.6,-82.555&to=35.609,-82.54",
            None,
        )
        .await;
    assert_eq!((s, v["error"]["code"].as_str()), (404, Some("no_roads")));

    let h2 = H::build(true, write_roads).await;
    let (s, st) = h2.json(reqwest::Method::GET, "/api/status", None).await;
    assert_eq!(s, 200);
    assert_eq!(st["maps"]["regions"][0]["directions"], true);
    let (s, v) = h2
        .json(
            reqwest::Method::GET,
            "/api/maps/route?from=35.6001,-82.555&to=35.609,-82.5401&profile=car",
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["region"], "test");
    assert_eq!(v["profile"], "car");
    assert!(v["distance_m"].as_f64().unwrap() > 1000.0);
    assert!(v["time_s"].as_f64().unwrap() > 0.0);
    assert!(v["line"].as_array().unwrap().len() >= 3);
    let steps = v["steps"].as_array().unwrap();
    assert_eq!(steps[0]["instruction"], "Head east on Main Street");
    assert_eq!(steps[1]["instruction"], "Turn left onto Second Street");
    assert_eq!(steps.last().unwrap()["maneuver"], "arrive");
    assert!(v["notice"].as_str().unwrap().contains("closed or damaged"));
    // Walking works too.
    let (s, v) = h2
        .json(
            reqwest::Method::GET,
            "/api/maps/route?from=35.6001,-82.555&to=35.609,-82.5401&profile=foot",
            None,
        )
        .await;
    assert_eq!((s, v["profile"].as_str()), (200, Some("foot")));
    // Bad input and points the graph cannot reach.
    for (path, status) in [
        ("/api/maps/route?from=35.6,-82.55", 400),
        ("/api/maps/route?from=35.6,-82.55&to=x", 400),
        (
            "/api/maps/route?from=35.6,-82.55&to=35.61,-82.54&profile=boat",
            400,
        ),
        ("/api/maps/route?from=35.85,-82.3&to=35.61,-82.54", 422),
        ("/api/maps/route?from=40,-80&to=35.61,-82.54", 404),
    ] {
        let (s, v) = h2.json(reqwest::Method::GET, path, None).await;
        assert_eq!(s, status, "{path}: {v}");
    }
}

#[tokio::test]
async fn chat_get_directions_links_the_route() {
    let h = H::build(true, |stick| {
        write_roads(stick);
        // A destination on the road graph.
        let g = GazetteerWriter::create(&stick.join("maps").join("gazetteer-test.sqlite")).unwrap();
        g.add("Second Street End", "locality", 35.6095, -82.5401)
            .unwrap();
        g.add("Asheville", "city", 35.5951, -82.5515).unwrap();
        g.finish().unwrap();
    })
    .await;
    let (s, _) = h
        .json(
            reqwest::Method::PUT,
            "/api/maps/here",
            Some(json!({ "lat": 35.6001, "lon": -82.555 })),
        )
        .await;
    assert_eq!(s, 200);
    let (_, chat) = h
        .json(reqwest::Method::POST, "/api/chats", Some(json!({})))
        .await;
    let id = chat["id"].as_str().unwrap();
    let r = h
        .client
        .post(format!("{}/api/chats/{id}/messages", h.base))
        .header("X-Prepstick-Token", TOKEN)
        .json(&json!({ "content": "How do I drive to the end of Second Street?" }))
        .send()
        .await
        .unwrap();
    let events = parse_sse(&r.text().await.unwrap());
    let tool = events
        .iter()
        .find(|(n, _)| n == "tool")
        .expect("tool event");
    assert_eq!(tool.1["name"], "get_directions");
    assert_eq!(
        tool.1["label"],
        "Finding a route from Asheville, NC to “Second Street end”"
    );
    let show = events
        .iter()
        .find(|(n, _)| n == "show_place")
        .expect("show_place");
    assert_eq!(show.1["name"], "Second Street End");
    assert_eq!(show.1["route"]["profile"], "car");
    assert_eq!(show.1["route"]["from_name"], "I’m here");
    assert!((show.1["route"]["from"][0].as_f64().unwrap() - 35.6001).abs() < 1e-6);

    {
        let reqs = h.mock.requests.lock().unwrap();
        let names: Vec<&str> = reqs[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"get_directions"), "{names:?}");
        let tool_msg = reqs[1]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["role"] == "tool")
            .unwrap();
        let content = tool_msg["content"].as_str().unwrap();
        assert!(
            content.contains("Turn left onto Second Street"),
            "{content}"
        );
        assert!(content.contains("closed or damaged"), "{content}");
        // The model is told the start is the "I'm here" spot.
        let system = reqs[0]["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("marked an \"I'm here\" spot"), "{system}");
        // The self-check judge sees the route it is checking.
        let judge = reqs
            .iter()
            .find(|r| r.get("response_format").is_some())
            .expect("a judge request");
        let judged = judge["messages"][1]["content"].as_str().unwrap();
        assert!(judged.contains("Offline map results"), "{judged}");
        assert!(judged.contains("Turn left onto Second Street"), "{judged}");
    }

    // Saved with the answer, so the link survives a reload.
    let (_, msgs) = h
        .json(
            reqwest::Method::GET,
            &format!("/api/chats/{id}/messages"),
            None,
        )
        .await;
    let answer = msgs.as_array().unwrap().last().unwrap();
    assert_eq!(answer["places"][0]["route"]["profile"], "car");
    // The model left out the closed-roads warning; the server adds it.
    let text = answer["content"].as_str().unwrap();
    assert!(
        text.ends_with(prepstick_maps::roads::NOTICE),
        "the route warning is always there: {text}"
    );
    let streamed: String = events
        .iter()
        .filter(|(n, _)| n == "delta")
        .filter_map(|(_, d)| d["text"].as_str())
        .collect();
    assert!(streamed.contains("Roads may be closed"), "{streamed}");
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

/// A world overview pack beside the test region: towns only.
fn write_world(stick: &Path) {
    let dir = stick.join("maps");
    std::fs::write(
        dir.join("basemap-world.pmtiles"),
        pmtiles::fake_header(1, 0, 8, [-180.0, -85.05, 180.0, 85.05]),
    )
    .unwrap();
    std::fs::write(
        dir.join("region-world.json"),
        r#"{"name":"World overview","schema":"protomaps","overview":true}"#,
    )
    .unwrap();
    let g = GazetteerWriter::create(&dir.join("gazetteer-world.sqlite")).unwrap();
    g.add_place(
        "Paris",
        "city",
        48.8534,
        2.3488,
        166,
        Some("Île-de-France, France"),
    )
    .unwrap();
    g.add_place(
        "Weaverville",
        "town",
        35.6971,
        -82.5606,
        120,
        Some("North Carolina, United States"),
    )
    .unwrap();
    g.finish().unwrap();
}

#[tokio::test]
async fn world_overview_comes_after_the_region() {
    let h = H::build(true, |stick| {
        write_world(stick);
        write_roads(stick);
    })
    .await;
    let (s, v) = h.json(reqwest::Method::GET, "/api/maps", None).await;
    assert_eq!(s, 200, "{v}");
    let world = v["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "world")
        .unwrap();
    assert_eq!(
        (world["schema"].as_str(), world["overview"].as_bool()),
        (Some("protomaps"), Some(true))
    );
    let (_, st) = h.json(reqwest::Method::GET, "/api/status", None).await;
    assert!(
        st["maps"]["regions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["overview"] == true)
    );
    let r = h.get("/maps/basemap-world.pmtiles").send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    // The regional Weaverville only; the world copy is the same town.
    let (_, hits) = h
        .json(reqwest::Method::GET, "/api/maps/places?q=weaverville", None)
        .await;
    assert_eq!(hits.as_array().unwrap().len(), 1, "{hits}");
    assert_eq!(hits[0]["region"], "test");
    let (_, hits) = h
        .json(
            reqwest::Method::GET,
            "/api/maps/places?q=paris&lat=35.6&lon=-82.55",
            None,
        )
        .await;
    assert_eq!(hits[0]["area"], "Île-de-France, France");
    assert_eq!(hits[0]["overview"], true);
    let (s, v) = h
        .json(
            reqwest::Method::GET,
            "/api/maps/spot?lat=48.86&lon=2.35",
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        (v["outside_region"].as_bool(), v["overview"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(v["notice"], prepstick_maps::WORLD_ONLY_NOTICE);
    assert_eq!(v["nearest"]["settlement"]["name"], "Paris");
    let (s, v) = h
        .json(
            reqwest::Method::GET,
            "/api/maps/route?from=35.6001,-82.555&to=48.85,2.35",
            None,
        )
        .await;
    assert_eq!(
        (s, v["error"]["code"].as_str()),
        (404, Some("no_detail")),
        "{v}"
    );
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("No detailed map here.")
    );
    // Inside the region, directions still work.
    let (s, _) = h
        .json(
            reqwest::Method::GET,
            "/api/maps/route?from=35.6001,-82.555&to=35.609,-82.5401",
            None,
        )
        .await;
    assert_eq!(s, 200);
}
