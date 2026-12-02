//! Offline maps: PMTiles files with HTTP range requests, region list, place
//! search, pins, and the `find_place` chat tool (docs/api.md "Maps").
//!
//! Everything sits behind the session guard like the rest of the server.

use std::sync::Arc;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use prepstick_common::StickPaths;
use prepstick_maps::{Maps, PinFile, PinInput, ShowPlace};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::error::{ApiError, ApiJson, ApiQuery, ApiResult};
use crate::state::AppState;

type S = State<Arc<AppState>>;

/// One pins read-modify-write at a time.
static PINS_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Bytes read per chunk when streaming a range.
const CHUNK: usize = 256 * 1024;

/// Bytes to read next when `left` bytes of a range remain: at most [`CHUNK`], and
/// computed in u64 so a range of 4 GiB or more is not cut short on 32-bit hosts.
fn chunk_len(left: u64) -> usize {
    left.min(CHUNK as u64) as usize
}

/// Open `maps/`. A missing folder is not an error (no regions).
pub fn open(paths: &StickPaths) -> (Option<Arc<Maps>>, Option<String>) {
    match Maps::open(&paths.maps()) {
        Ok(m) => {
            for p in &m.problems {
                tracing::warn!("map file skipped: {p}");
            }
            (Some(Arc::new(m)), None)
        }
        Err(e) => {
            tracing::error!("maps failed to open: {e:#}");
            (None, Some(format!("{e:#}")))
        }
    }
}

fn maps_missing(state: &AppState) -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "maps_unavailable",
        format!(
            "The maps could not be opened{}.",
            state
                .maps_error
                .as_deref()
                .map(|e| format!(": {e}"))
                .unwrap_or_default()
        ),
    )
}

fn maps(state: &AppState) -> ApiResult<Arc<Maps>> {
    state.maps.clone().ok_or_else(|| maps_missing(state))
}

/// `maps` section of `/api/status`.
pub fn status(state: &AppState) -> Value {
    match &state.maps {
        Some(m) => json!({
            "available": !m.is_empty(),
            "regions": m.regions().iter().map(|r| json!({
                "id": r.id,
                "name": r.name,
                "layers": r.layers.iter().map(|l| l.kind.as_str()).collect::<Vec<_>>(),
                "places": r.gazetteer.is_some(),
                "directions": r.roads.is_some(),
                "overview": r.overview,
                "size_bytes": r.size_bytes,
            })).collect::<Vec<_>>(),
            "error": Value::Null,
        }),
        None => json!({ "available": false, "regions": [], "error": state.maps_error }),
    }
}

// ---------- region packs ----------

pub async fn packs(State(state): S) -> ApiResult<Json<Value>> {
    let m = maps(&state)?;
    let md = tokio::task::spawn_blocking({
        let m = Arc::clone(&m);
        move || m.attribution_md()
    })
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(json!({
        "regions": m.regions(),
        "attribution": prepstick_maps::OSM_ATTRIBUTION,
        "attribution_md": md,
    })))
}

// ---------- place search ----------

#[derive(Deserialize)]
pub struct PlaceQuery {
    pub q: Option<String>,
    pub limit: Option<usize>,
    /// Sort by distance from here when both are given (for example the map centre).
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

pub async fn places(State(state): S, ApiQuery(q): ApiQuery<PlaceQuery>) -> ApiResult<Json<Value>> {
    let m = maps(&state)?;
    let query = q.q.unwrap_or_default().trim().to_string();
    if query.is_empty() {
        return Ok(Json(json!([])));
    }
    let limit = q.limit.unwrap_or(10).clamp(1, 50);
    let near = match (q.lat, q.lon) {
        (Some(lat), Some(lon)) if prepstick_maps::pins::valid_point(lat, lon) => Some((lat, lon)),
        _ => None,
    };
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        Ok(match near {
            Some((lat, lon)) => json!(
                m.search_near(&query, lat, lon, limit)?
                    .into_iter()
                    .map(|(p, d)| {
                        let mut v = json!(p);
                        v["distance_km"] = json!((d * 10.0).round() / 10.0);
                        v
                    })
                    .collect::<Vec<_>>()
            ),
            None => json!(m.search(&query, limit)?),
        })
    })
    .await
    .map_err(ApiError::internal)??;
    Ok(Json(out))
}

// ---------- ask about this spot ----------

#[derive(Deserialize)]
pub struct SpotQuery {
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

/// `GET /api/maps/spot?lat&lon`: nearest places and safety places for "Ask about
/// this spot". Elevation and overlay hits come from the tiles in the browser.
pub async fn spot(State(state): S, ApiQuery(q): ApiQuery<SpotQuery>) -> ApiResult<Json<Value>> {
    let m = maps(&state)?;
    let (Some(lat), Some(lon)) = (q.lat, q.lon) else {
        return Err(ApiError::bad_request("lat and lon are required."));
    };
    if !prepstick_maps::pins::valid_point(lat, lon) {
        return Err(ApiError::bad_request("lat or lon is out of range."));
    }
    let out = tokio::task::spawn_blocking(move || m.spot(lat, lon))
        .await
        .map_err(ApiError::internal)??;
    Ok(Json(json!(out)))
}

// ---------- directions ----------

#[derive(Deserialize)]
pub struct RouteQuery {
    /// `lat,lon`
    pub from: Option<String>,
    pub to: Option<String>,
    /// `car` (default) or `foot`.
    pub profile: Option<String>,
}

/// `"35.6,-82.55"` → (lat, lon).
pub fn parse_point(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once(',')?;
    let (lat, lon) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
    prepstick_maps::pins::valid_point(lat, lon).then_some((lat, lon))
}

fn route_error(e: &prepstick_maps::RouteFailure) -> ApiError {
    use prepstick_maps::RouteFailure;
    match e {
        RouteFailure::NoRoads => ApiError::new(StatusCode::NOT_FOUND, "no_roads", e.to_string()),
        RouteFailure::NoDetail => ApiError::new(StatusCode::NOT_FOUND, "no_detail", e.to_string()),
        RouteFailure::Load(_) => ApiError::internal(e.to_string()),
        RouteFailure::Route(_) => {
            ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "no_route", e.to_string())
        }
    }
}

/// `GET /api/maps/route?from=lat,lon&to=lat,lon&profile=car|foot`: turn-by-turn
/// directions over the region's road graph. It knows nothing about closures.
pub async fn route(State(state): S, ApiQuery(q): ApiQuery<RouteQuery>) -> ApiResult<Json<Value>> {
    let m = maps(&state)?;
    let from = q.from.as_deref().and_then(parse_point);
    let to = q.to.as_deref().and_then(parse_point);
    let (Some(from), Some(to)) = (from, to) else {
        return Err(ApiError::bad_request(
            "from and to are required, each as lat,lon.",
        ));
    };
    let profile = match q.profile.as_deref() {
        None | Some("") => prepstick_maps::Profile::Car,
        Some(p) => prepstick_maps::Profile::parse(p)
            .ok_or_else(|| ApiError::bad_request("profile is car or foot."))?,
    };
    if !m.has_roads() {
        return Err(route_error(&prepstick_maps::RouteFailure::NoRoads));
    }
    let out = tokio::task::spawn_blocking(move || m.route(from, to, profile))
        .await
        .map_err(ApiError::internal)?;
    match out {
        Ok((region, r)) => {
            let mut v = json!(r);
            v["region"] = json!(region);
            Ok(Json(v))
        }
        Err(e) => Err(route_error(&e)),
    }
}

// ---------- pins ----------

/// Associated data for the sealed pins file.
const PINS_AAD: &str = "pins";

/// Read `data/pins.json`, opening it when it is sealed (passphrase lock). A missing file
/// is an empty one. A plain file is read even with the lock set (left by a stick pulled
/// while the lock was set or removed); it is sealed again on the next save or unlock.
fn read_pins(state: &AppState, path: &std::path::Path) -> anyhow::Result<PinFile> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(PinFile {
                version: 1,
                ..Default::default()
            });
        }
        Err(e) => return Err(e.into()),
    };
    if !bytes.starts_with(crate::vault::PREFIX.as_bytes()) {
        return Ok(serde_json::from_slice(&bytes)?);
    }
    let sealed = std::str::from_utf8(&bytes)?.trim();
    match state.db.with_key(|k| k.map(|k| k.open(PINS_AAD, sealed)))? {
        Some(plain) => Ok(serde_json::from_slice(&plain?)?),
        None => anyhow::bail!("the pins file is sealed but no passphrase is set"),
    }
}

/// Save `data/pins.json`, sealed when the passphrase lock is set.
fn write_pins(state: &AppState, path: &std::path::Path, file: &PinFile) -> anyhow::Result<()> {
    let json = zeroize::Zeroizing::new(serde_json::to_vec_pretty(file)?);
    match state.db.with_key(|k| k.map(|k| k.seal(PINS_AAD, &json)))? {
        Some(sealed) => prepstick_maps::pins::write_atomic(path, sealed.as_bytes()),
        None => prepstick_maps::pins::write_atomic(path, &json),
    }
}

fn pins_error(path: &std::path::Path, e: anyhow::Error) -> ApiError {
    if crate::db::is_locked_error(&e) {
        ApiError::locked()
    } else {
        ApiError::internal(format!("pins file {} is damaged: {e:#}", path.display()))
    }
}

async fn with_pins<T: Send + 'static>(
    state: &Arc<AppState>,
    f: impl FnOnce(&mut PinFile) -> Result<(T, bool), ApiError> + Send + 'static,
) -> ApiResult<T> {
    let _lock = PINS_LOCK.lock().await;
    let path = state.data.pins();
    let state = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        let mut file = read_pins(&state, &path).map_err(|e| pins_error(&path, e))?;
        let (out, changed) = f(&mut file)?;
        if changed {
            write_pins(&state, &path, &file).map_err(ApiError::from)?;
        }
        Ok(out)
    })
    .await
    .map_err(ApiError::internal)?
}

/// After the passphrase is set or Prep Stick is unlocked: seal a plain pins file.
pub async fn reseal_pins(state: &Arc<AppState>) -> ApiResult<()> {
    let _lock = PINS_LOCK.lock().await;
    let path = state.data.pins();
    let state = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        let plain = std::fs::read(&path)
            .map(|b| !b.starts_with(crate::vault::PREFIX.as_bytes()))
            .unwrap_or(false);
        if plain {
            let file = read_pins(&state, &path).map_err(|e| pins_error(&path, e))?;
            write_pins(&state, &path, &file).map_err(ApiError::from)?;
        }
        Ok(())
    })
    .await
    .map_err(ApiError::internal)?
}

/// Before the passphrase is removed: store the pins file as plain JSON again.
pub async fn unseal_pins(state: &Arc<AppState>) -> ApiResult<()> {
    let _lock = PINS_LOCK.lock().await;
    let path = state.data.pins();
    let state = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        if !path.exists() {
            return Ok(());
        }
        let file = read_pins(&state, &path).map_err(|e| pins_error(&path, e))?;
        file.save(&path).map_err(ApiError::from)
    })
    .await
    .map_err(ApiError::internal)?
}

pub async fn list_pins(State(state): S) -> ApiResult<Json<PinFile>> {
    Ok(Json(with_pins(&state, |f| Ok((f.clone(), false))).await?))
}

#[derive(Deserialize, Default)]
pub struct PinBody {
    pub name: Option<String>,
    pub note: Option<String>,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
}

impl From<PinBody> for PinInput {
    fn from(b: PinBody) -> Self {
        PinInput {
            name: b.name,
            note: b.note,
            lat: b.lat,
            lon: b.lon,
        }
    }
}

/// How far (degrees) outside a region's bounds a pin may sit: a little past the edge
/// is fine, another state is not.
const PIN_MARGIN_DEG: f64 = 0.25;

/// `400` for a point far outside every installed map region. With no region bounds
/// to check against, any valid coordinate is accepted (the pins file checks ranges).
fn check_on_map(state: &AppState, lat: Option<f64>, lon: Option<f64>) -> ApiResult<()> {
    let (Some(lat), Some(lon)) = (lat, lon) else {
        return Ok(());
    };
    let Some(m) = state.maps.as_ref() else {
        return Ok(());
    };
    let bounds: Vec<[f64; 4]> = m.regions().iter().filter_map(|r| r.bounds).collect();
    if bounds.is_empty() {
        return Ok(());
    }
    let inside = bounds.iter().any(|b| {
        lon >= b[0] - PIN_MARGIN_DEG
            && lat >= b[1] - PIN_MARGIN_DEG
            && lon <= b[2] + PIN_MARGIN_DEG
            && lat <= b[3] + PIN_MARGIN_DEG
    });
    if inside {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "That point is outside the maps on this stick.",
        ))
    }
}

pub async fn add_pin(State(state): S, ApiJson(body): ApiJson<PinBody>) -> ApiResult<Json<Value>> {
    check_on_map(&state, body.lat, body.lon)?;
    let pin = with_pins(&state, move |f| {
        let pin = f.add(body.into()).map_err(ApiError::bad_request)?;
        Ok((pin, true))
    })
    .await?;
    Ok(Json(json!(pin)))
}

pub async fn update_pin(
    State(state): S,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<PinBody>,
) -> ApiResult<Json<Value>> {
    check_on_map(&state, body.lat, body.lon)?;
    let pin = with_pins(&state, move |f| match f.update(&id, body.into()) {
        Ok(Some(p)) => Ok((p, true)),
        Ok(None) => Err(ApiError::not_found("No pin with that id.")),
        Err(e) => Err(ApiError::bad_request(e)),
    })
    .await?;
    Ok(Json(json!(pin)))
}

pub async fn delete_pin(State(state): S, Path(id): Path<String>) -> ApiResult<StatusCode> {
    with_pins(&state, move |f| {
        if f.remove(&id) {
            Ok(((), true))
        } else {
            Err(ApiError::not_found("No pin with that id."))
        }
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct HereBody {
    pub lat: f64,
    pub lon: f64,
}

pub async fn set_here(State(state): S, ApiJson(body): ApiJson<HereBody>) -> ApiResult<Json<Value>> {
    check_on_map(&state, Some(body.lat), Some(body.lon))?;
    let here = with_pins(&state, move |f| {
        let h = f
            .set_here(body.lat, body.lon)
            .map_err(ApiError::bad_request)?;
        Ok((h, true))
    })
    .await?;
    Ok(Json(json!(here)))
}

pub async fn clear_here(State(state): S) -> ApiResult<StatusCode> {
    with_pins(&state, |f| {
        let changed = f.here.take().is_some();
        Ok(((), changed))
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---------- tiles with HTTP range ----------

#[derive(Debug, PartialEq, Eq)]
pub enum RangeSpec {
    /// No usable Range header: send the whole file with 200.
    Full,
    /// Inclusive byte range.
    Part(u64, u64),
    Unsatisfiable,
}

/// Parse a `Range` header for a file of `len` bytes (RFC 9110). Only one range is
/// served; unknown units, several ranges, or malformed values fall back to the
/// whole file, which the RFC allows.
pub fn parse_range(header: Option<&str>, len: u64) -> RangeSpec {
    let Some(spec) = header.map(str::trim).and_then(|h| h.strip_prefix("bytes=")) else {
        return RangeSpec::Full;
    };
    let spec = spec.trim();
    if spec.contains(',') {
        return RangeSpec::Full;
    }
    let Some((a, b)) = spec.split_once('-') else {
        return RangeSpec::Full;
    };
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() {
        // Suffix: the last n bytes.
        let Ok(n) = b.parse::<u64>() else {
            return RangeSpec::Full;
        };
        if n == 0 || len == 0 {
            return RangeSpec::Unsatisfiable;
        }
        return RangeSpec::Part(len.saturating_sub(n), len - 1);
    }
    let Ok(start) = a.parse::<u64>() else {
        return RangeSpec::Full;
    };
    let end = if b.is_empty() {
        u64::MAX
    } else {
        match b.parse::<u64>() {
            Ok(e) if e >= start => e,
            _ => return RangeSpec::Full,
        }
    };
    if start >= len {
        return RangeSpec::Unsatisfiable;
    }
    RangeSpec::Part(start, end.min(len - 1))
}

pub async fn tile_file(State(state): S, Path(file): Path<String>, headers: HeaderMap) -> Response {
    let Some(path) = state.maps.as_ref().and_then(|m| m.tile_path(&file)) else {
        return ApiError::not_found("No map file with that name.").into_response();
    };
    let meta = match tokio::fs::metadata(&path).await {
        Ok(m) => m,
        Err(_) => return ApiError::not_found("No map file with that name.").into_response(),
    };
    let len = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let etag = format!("\"{len:x}-{mtime:x}\"");
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (status, start, end) = match parse_range(range, len) {
        RangeSpec::Full => (StatusCode::OK, 0, len.saturating_sub(1)),
        RangeSpec::Part(s, e) => (StatusCode::PARTIAL_CONTENT, s, e),
        RangeSpec::Unsatisfiable => {
            let mut r = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            let h = r.headers_mut();
            h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            if let Ok(v) = HeaderValue::from_str(&format!("bytes */{len}")) {
                h.insert(header::CONTENT_RANGE, v);
            }
            return r;
        }
    };
    let count = if len == 0 { 0 } else { end - start + 1 };
    let mut f = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(e) => return ApiError::internal(e).into_response(),
    };
    if start > 0
        && let Err(e) = f.seek(std::io::SeekFrom::Start(start)).await
    {
        return ApiError::internal(e).into_response();
    }
    // Offsets and lengths stay u64 (a continent's archive is many GB). A tile is
    // usually a few KB, and the map asks for dozens at once, so the buffer is no
    // bigger than the range.
    let body = Body::from_stream(async_stream::stream! {
        let mut left = count;
        let mut buf = vec![0u8; chunk_len(left)];
        while left > 0 {
            let want = chunk_len(left);
            match f.read(&mut buf[..want]).await {
                Ok(0) => break,
                Ok(n) => {
                    left -= n as u64;
                    yield Ok::<Bytes, std::io::Error>(Bytes::copy_from_slice(&buf[..n]));
                }
                Err(e) => {
                    yield Err(e);
                    break;
                }
            }
        }
    });
    let mut b = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, count)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::ETAG, etag);
    if status == StatusCode::PARTIAL_CONTENT {
        b = b.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"));
    }
    b.body(body)
        .unwrap_or_else(|e| ApiError::internal(e).into_response())
}

// ---------- chat tool ----------

/// Map tools and prompt, when a gazetteer is installed.
pub fn chat_tools(state: &AppState) -> Option<(Value, String)> {
    let m = state.maps.as_ref().filter(|m| m.has_gazetteer())?;
    let mut prompt = prepstick_maps::tools::system_prompt(m);
    if here(state).is_some() {
        prompt.push_str(prepstick_maps::tools::HERE_PROMPT);
    }
    Some((prepstick_maps::tools::definitions(m.has_roads()), prompt))
}

/// The user's "I'm here" spot, if set (and readable: a locked stick has none).
fn here(state: &AppState) -> Option<(f64, f64)> {
    // The pins file is small; it is read each time because it may need the data key.
    read_pins(state, &state.data.pins())
        .ok()
        .and_then(|f| f.here)
        .map(|h| (h.lat, h.lon))
}

/// Append the map tools to the library's, and the map prompt to its prompt.
pub fn merge_tools(
    state: &AppState,
    defs: Option<Value>,
    prompt: String,
) -> (Option<Value>, String) {
    let Some((map_defs, map_prompt)) = chat_tools(state) else {
        return (defs, prompt);
    };
    let mut all = match defs {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    };
    if let Value::Array(m) = map_defs {
        all.extend(m);
    }
    let prompt = if prompt.trim().is_empty() {
        map_prompt
    } else {
        format!("{}\n{map_prompt}", prompt.trim_end())
    };
    (Some(Value::Array(all)), prompt)
}

pub fn is_map_tool(name: &str) -> bool {
    prepstick_maps::tools::is_map_tool(name)
}

/// UI label for a tool call (map tools here, library tools in the library crate).
pub fn tool_label(name: &str, arguments: &str) -> String {
    if is_map_tool(name) {
        prepstick_maps::tools::tool_label(name, arguments)
    } else {
        prepstick_library::tools::label(name, arguments)
    }
}

/// Run a map tool (`find_place` or `get_directions`) for an answer to `question`.
/// Returns the tool message content and what the UI should show. With "I'm here" set,
/// a start the user never named is dropped so the tool starts from the spot
/// (`prepstick_maps::tools::drop_unasked_start`).
pub async fn run_map_tool(
    state: &AppState,
    name: &str,
    arguments: &str,
    question: &str,
) -> (String, Option<ShowPlace>) {
    let here = here(state);
    let arguments = match here {
        Some(_) => prepstick_maps::tools::drop_unasked_start(name, arguments, question),
        None => arguments.to_string(),
    };
    if !prepstick_maps::tools::is_directions_tool(name) {
        return find_place(state, &arguments, here).await;
    }
    let Some(m) = state.maps.clone().filter(|m| m.has_roads()) else {
        return (
            "Directions are not available: this stick has no road map. Answer without them.".into(),
            None,
        );
    };
    let args = arguments;
    match tokio::task::spawn_blocking(move || prepstick_maps::tools::directions(&m, &args, here))
        .await
    {
        Ok(out) => (out.content, out.show),
        Err(e) => {
            tracing::error!("get_directions failed: {e}");
            ("The route search failed. Answer without it.".into(), None)
        }
    }
}

/// Run `find_place`. Returns the tool message content and what the UI should show.
async fn find_place(
    state: &AppState,
    arguments: &str,
    here: Option<(f64, f64)>,
) -> (String, Option<ShowPlace>) {
    let Some(m) = state.maps.clone().filter(|m| m.has_gazetteer()) else {
        return (
            "The map is not available right now. Answer without it.".into(),
            None,
        );
    };
    let args = arguments.to_string();
    match tokio::task::spawn_blocking(move || prepstick_maps::tools::execute(&m, &args, here)).await
    {
        Ok(out) => (out.content, out.show),
        Err(e) => {
            tracing::error!("find_place failed: {e}");
            ("The map search failed. Answer without it.".into(), None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_may_read_map_lookups() {
        use axum::http::Method;
        assert!(crate::auth::lan_allowed(&Method::GET, "/api/maps/spot"));
        assert!(crate::auth::lan_allowed(&Method::GET, "/api/maps/route"));
        assert!(!crate::auth::lan_allowed(&Method::POST, "/api/maps/spot"));
    }

    #[test]
    fn route_points() {
        assert_eq!(parse_point("35.6,-82.55"), Some((35.6, -82.55)));
        assert_eq!(parse_point(" 35.6 , -82.55 "), Some((35.6, -82.55)));
        assert_eq!(parse_point("95,0"), None);
        assert_eq!(parse_point("35.6"), None);
        assert_eq!(parse_point("a,b"), None);
    }

    #[test]
    fn range_parsing() {
        use RangeSpec::*;
        assert_eq!(parse_range(None, 100), Full);
        assert_eq!(parse_range(Some("bytes=0-9"), 100), Part(0, 9));
        assert_eq!(parse_range(Some("bytes=90-"), 100), Part(90, 99));
        assert_eq!(parse_range(Some("bytes=90-500"), 100), Part(90, 99));
        assert_eq!(parse_range(Some("bytes=-10"), 100), Part(90, 99));
        assert_eq!(parse_range(Some("bytes=-500"), 100), Part(0, 99));
        assert_eq!(parse_range(Some("bytes=100-"), 100), Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=-0"), 100), Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=0-1"), 0), Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=5-1"), 100), Full);
        assert_eq!(parse_range(Some("bytes=0-1,5-6"), 100), Full);
        assert_eq!(parse_range(Some("items=0-1"), 100), Full);
        assert_eq!(parse_range(Some("bytes=x-1"), 100), Full);
        // A continent's archive: offsets past 4 GiB.
        let len = 20_000_000_000u64;
        assert_eq!(
            parse_range(Some("bytes=17179869184-17179869199"), len),
            Part(17_179_869_184, 17_179_869_199)
        );
        assert_eq!(parse_range(Some("bytes=-16"), len), Part(len - 16, len - 1));
        assert_eq!(
            parse_range(Some("bytes=19999999999-"), len),
            Part(len - 1, len - 1)
        );
    }

    /// What matters is 32-bit hosts, where a `left as usize` cast would cut 4 GiB
    /// to 0. CI builds 64-bit only, where that cast passes these too: they pin
    /// the arithmetic, they do not prove it on a 32-bit build.
    #[test]
    fn chunks_are_cut_in_u64() {
        assert_eq!(chunk_len(0), 0);
        assert_eq!(chunk_len(10), 10);
        assert_eq!(chunk_len(CHUNK as u64 + 1), CHUNK);
        // 4 GiB exactly would be 0 if cast to a 32-bit usize first.
        assert_eq!(chunk_len(1 << 32), CHUNK);
        assert_eq!(chunk_len(u64::MAX), CHUNK);
    }
}
