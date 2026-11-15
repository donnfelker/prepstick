//! Session token, cookie, and Host header checks (docs/api.md, "Session and security").

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use futures::StreamExt;
use tokio_util::sync::CancellationToken;

use crate::error::{ApiError, code_for};
use crate::lan::{Client, DEVICE_COOKIE, Listener};
use crate::state::AppState;

pub const COOKIE: &str = "prepstick_session";
pub const TOKEN_HEADER: &str = "x-prepstick-token";

const NOT_AUTHORIZED_PAGE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Prep Stick</title></head><body style=\"font-family: system-ui, sans-serif; padding: 2rem\"><h1>Open Prep Stick from its launcher</h1><p>This page only works when Prep Stick opens it for you. Double-click the Prep Stick launcher on the stick to start it again.</p></body></html>";

/// Content-Security-Policy on every HTML response. No remote hosts. `style-src
/// 'unsafe-inline'` is for Svelte and MapLibre inline styles; `worker-src 'self' blob:` is
/// for the MapLibre worker; `img-src blob:` for MapLibre images built in memory.
pub const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self' blob:; child-src 'self' blob:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Compare without stopping at the first different byte.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn host_is(headers: &HeaderMap, want: &str) -> bool {
    headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h == want)
}

/// A state-changing request on the LAN listener must come from the LAN page itself.
fn same_origin_lan(headers: &HeaderMap, origin: &str) -> bool {
    if let Some(o) = headers.get(header::ORIGIN) {
        return o.to_str().is_ok_and(|o| o == origin);
    }
    headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == "same-origin")
}

fn host_ok(headers: &HeaderMap, port: u16) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|h| h.to_str().ok()) else {
        return false;
    };
    host == format!("127.0.0.1:{port}") || host.eq_ignore_ascii_case(&format!("localhost:{port}"))
}

/// A state-changing request (anything but GET, HEAD, OPTIONS) authenticated by the
/// cookie must come from the app's own page. A page on another 127.0.0.1 port is
/// same-site, so `SameSite=Strict` still sends the cookie; the Origin check stops it.
/// Browsers send `Origin` on every non-GET fetch and form post; `Sec-Fetch-Site:
/// same-origin` is accepted when `Origin` is missing.
fn same_origin(headers: &HeaderMap, port: u16) -> bool {
    if let Some(origin) = headers.get(header::ORIGIN) {
        let Ok(origin) = origin.to_str() else {
            return false;
        };
        return origin == format!("http://127.0.0.1:{port}")
            || origin.eq_ignore_ascii_case(&format!("http://localhost:{port}"));
    }
    headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == "same-origin")
}

fn is_safe_method(m: &Method) -> bool {
    matches!(*m, Method::GET | Method::HEAD | Method::OPTIONS)
}

fn cookie_token(headers: &HeaderMap) -> Option<&str> {
    cookie_named(headers, COOKIE)
}

fn cookie_named<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

fn unauthorized(path: &str) -> Response {
    let mut resp = unauthorized_inner(path);
    add_security_headers(&mut resp);
    resp
}

fn unauthorized_inner(path: &str) -> Response {
    if path.starts_with("/api/") {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Open Prep Stick from its launcher.",
        )
        .into_response()
    } else {
        (StatusCode::UNAUTHORIZED, Html(NOT_AUTHORIZED_PAGE)).into_response()
    }
}

/// Every request goes through here. The listener it came in on decides the rules.
pub async fn guard(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    match req.extensions().get::<Listener>().copied() {
        Some(Listener::Loopback) => loopback_guard(state, req, next).await,
        Some(Listener::Lan) => lan_guard(state, req, next).await,
        None => finish(lan_error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Unknown listener.",
        )),
    }
}

async fn loopback_guard(state: Arc<AppState>, mut req: Request, next: Next) -> Response {
    let port = state.port();
    if !host_ok(req.headers(), port) {
        let mut resp = ApiError::new(
            StatusCode::FORBIDDEN,
            "bad_host",
            "Requests must use 127.0.0.1 or localhost.",
        )
        .into_response();
        add_security_headers(&mut resp);
        return resp;
    }
    let token = state.token.as_bytes();
    let path = req.uri().path().to_string();

    // Launcher link: /?token=... sets the cookie and redirects to a clean URL.
    if path == "/"
        && let Ok(Query(q)) = Query::<HashMap<String, String>>::try_from_uri(req.uri())
        && let Some(given) = q.get("token")
    {
        if !ct_eq(given.as_bytes(), token) {
            return unauthorized(&path);
        }
        let cookie = format!(
            "{COOKIE}={}; HttpOnly; SameSite=Strict; Path=/",
            state.token
        );
        let mut resp = (StatusCode::SEE_OTHER, [(header::LOCATION, "/")]).into_response();
        if let Ok(v) = HeaderValue::from_str(&cookie) {
            resp.headers_mut().insert(header::SET_COOKIE, v);
        }
        return resp;
    }

    let headers = req.headers();
    let header_ok = headers
        .get(TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| ct_eq(v.as_bytes(), token));
    let cookie_ok = cookie_token(headers).is_some_and(|v| ct_eq(v.as_bytes(), token));
    if !header_ok && !cookie_ok {
        return unauthorized(&path);
    }
    // The token header cannot be set by another site (it would need a CORS preflight,
    // which this server never allows), so only cookie requests need the Origin check.
    if !header_ok && !is_safe_method(req.method()) && !same_origin(headers, port) {
        return forbidden_origin();
    }

    if let Some(resp) = crate::lock_api::gate(&state, req.method(), &path) {
        return finish(resp);
    }
    req.extensions_mut().insert(Client::Local);
    let resp = next.run(req).await;
    let mut resp = if path.starts_with("/api/") {
        json_error_body(resp).await
    } else {
        resp
    };
    add_security_headers(&mut resp);
    resp
}

/// The LAN listener (phone access). Host must be the LAN address; static UI files and
/// `POST /api/pair` are open; everything else needs a paired device cookie and must be
/// on the allow list. The loopback session token is not accepted here.
async fn lan_guard(state: Arc<AppState>, mut req: Request, next: Next) -> Response {
    let (Some(addr), Some(stop)) = (state.lan.active_addr(), state.lan.stop_token()) else {
        // The listener is shutting down.
        return finish(lan_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "lan_off",
            "Phone access is off.",
        ));
    };
    let host = addr.to_string();
    if !host_is(req.headers(), &host) {
        return finish(lan_error(
            StatusCode::FORBIDDEN,
            "bad_host",
            "Use the address shown on the computer running Prep Stick.",
        ));
    }
    let origin = format!("http://{host}");
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    // `/library/` serves pack files (original PDFs, pictures): paired phones only.
    let is_api =
        path.starts_with("/api/") || path.starts_with("/maps/") || path.starts_with("/library/");

    // The UI files hold no user data; the page needs them to show the pairing screen.
    if !is_api {
        if !matches!(method, Method::GET | Method::HEAD) {
            return finish(lan_error(
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                "Method not allowed.",
            ));
        }
        let resp = next.run(req).await;
        return finish(cut_on(resp, stop, None));
    }

    if path == "/api/pair" {
        if !is_safe_method(&method) && !same_origin_lan(req.headers(), &origin) {
            return forbidden_origin();
        }
        let resp = json_error_body(next.run(req).await).await;
        return finish(cut_on(resp, stop, None));
    }

    let device = cookie_named(req.headers(), DEVICE_COOKIE).and_then(|t| state.lan.authenticate(t));
    let Some((device_id, revoked)) = device else {
        return finish(lan_error(
            StatusCode::UNAUTHORIZED,
            "pair_required",
            "Pair this phone first. On the computer running Prep Stick, open Settings, Phone access.",
        ));
    };
    if !is_safe_method(&method) && !same_origin_lan(req.headers(), &origin) {
        return forbidden_origin();
    }
    if !lan_allowed(&method, &path) {
        return finish(lan_error(
            StatusCode::FORBIDDEN,
            "computer_only",
            "This can only be done on the computer running Prep Stick.",
        ));
    }
    if let Some(resp) = crate::lock_api::gate(&state, &method, &path) {
        return finish(resp);
    }
    req.extensions_mut().insert(Client::Phone { device_id });
    let resp = json_error_body(next.run(req).await).await;
    finish(cut_on(resp, stop, Some(revoked)))
}

/// What a paired phone may call. Default deny: a new route is computer-only until it is
/// listed here (see docs/api.md "Phone access").
///
/// Not listed, so computer only: `/api/quit`, `PUT /api/settings`, `/api/models/switch`,
/// `/api/lan*`, and anything unknown.
pub fn lan_allowed(method: &Method, path: &str) -> bool {
    let read = matches!(*method, Method::GET | Method::HEAD);
    let under = |prefix: &str| {
        path == prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    match path {
        "/api/status" | "/api/about" | "/api/settings" => read,
        "/api/heartbeat" => *method == Method::POST,
        // Voice input: a phone records with its file input and sends it here.
        "/api/transcribe" => *method == Method::POST,
        _ if under("/api/chats") => true,
        _ if under("/api/notes") => true,
        _ if under("/api/documents") => true,
        _ if under("/api/maps/pins") || path == "/api/maps/here" => true,
        _ if under("/api/library") || under("/api/maps") || under("/maps") || under("/library") => {
            read
        }
        _ => false,
    }
}

fn lan_error(status: StatusCode, code: &'static str, message: &str) -> Response {
    ApiError::new(status, code, message.to_string()).into_response()
}

/// Every `/api/*` response is `Cache-Control: no-store`: chats, notes, documents,
/// pins, transcripts and photos must not land in the host browser's disk cache.
/// Library pack files, map tiles and UI assets set their own caching.
pub async fn no_store_api(req: Request, next: Next) -> Response {
    let api = req.uri().path().starts_with("/api/");
    let mut resp = next.run(req).await;
    if api {
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    resp
}

fn finish(mut resp: Response) -> Response {
    add_security_headers(&mut resp);
    resp
}

/// End the response body when phone access turns off or the device is removed, so an
/// answer stream or a large map file stops at once.
fn cut_on(resp: Response, stop: CancellationToken, revoked: Option<CancellationToken>) -> Response {
    let (parts, body) = resp.into_parts();
    let ended = async move {
        match revoked {
            Some(r) => tokio::select! {
                _ = stop.cancelled() => {}
                _ = r.cancelled() => {}
            },
            None => stop.cancelled().await,
        }
    };
    let stream = body.into_data_stream().take_until(Box::pin(ended));
    Response::from_parts(parts, Body::from_stream(stream))
}

fn forbidden_origin() -> Response {
    let mut resp = ApiError::new(
        StatusCode::FORBIDDEN,
        "bad_origin",
        "This request did not come from the Prep Stick page.",
    )
    .into_response();
    add_security_headers(&mut resp);
    resp
}

fn add_security_headers(resp: &mut Response) {
    let is_html = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    let h = resp.headers_mut();
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    if is_html {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        );
    }
}

/// API errors that axum or a layer produced as plain text (a wrong method, a body over
/// the size limit) get the standard `{ "error": { "code", "message" } }` body.
async fn json_error_body(resp: Response) -> Response {
    let status = resp.status();
    if !(status.is_client_error() || status.is_server_error()) {
        return resp;
    }
    let is_json = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"));
    if is_json {
        return resp;
    }
    let body = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap_or_default();
    let text = String::from_utf8_lossy(&body).trim().to_string();
    let message = if text.is_empty() {
        status
            .canonical_reason()
            .unwrap_or("Request failed")
            .to_string()
    } else {
        text
    };
    ApiError::new(status, code_for(status), message).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_compare() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"abcd"));
    }

    #[test]
    fn origin_must_be_the_app() {
        let with = |name: &'static str, v: &'static str| {
            let mut h = HeaderMap::new();
            h.insert(name, HeaderValue::from_static(v));
            h
        };
        assert!(same_origin(&with("origin", "http://127.0.0.1:4000"), 4000));
        assert!(same_origin(&with("origin", "http://localhost:4000"), 4000));
        assert!(!same_origin(&with("origin", "http://127.0.0.1:4001"), 4000));
        assert!(!same_origin(&with("origin", "null"), 4000));
        assert!(!same_origin(
            &with("origin", "https://127.0.0.1:4000"),
            4000
        ));
        assert!(same_origin(&with("sec-fetch-site", "same-origin"), 4000));
        assert!(!same_origin(&with("sec-fetch-site", "same-site"), 4000));
        assert!(!same_origin(&HeaderMap::new(), 4000));
    }

    #[tokio::test]
    async fn revoking_cuts_an_open_response() {
        // A body that sends one chunk and then never ends (like an answer stream).
        let body = Body::from_stream(
            futures::stream::iter([Ok::<_, std::io::Error>(bytes_of("first"))])
                .chain(futures::stream::pending()),
        );
        let stop = CancellationToken::new();
        let revoked = CancellationToken::new();
        let resp = cut_on(Response::new(body), stop.clone(), Some(revoked.clone()));
        let mut stream = resp.into_body().into_data_stream();
        assert_eq!(&stream.next().await.unwrap().unwrap()[..], b"first");
        let r = revoked.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            r.cancel();
        });
        let end = tokio::time::timeout(std::time::Duration::from_secs(2), stream.next()).await;
        assert!(
            matches!(end, Ok(None)),
            "the body ends when the device is revoked"
        );
    }

    fn bytes_of(s: &'static str) -> axum::body::Bytes {
        axum::body::Bytes::from_static(s.as_bytes())
    }

    #[test]
    fn phones_get_the_allow_list_only() {
        let ok = |m: Method, p: &str| lan_allowed(&m, p);
        assert!(ok(Method::GET, "/api/status"));
        assert!(ok(Method::POST, "/api/heartbeat"));
        assert!(ok(Method::GET, "/api/chats"));
        assert!(ok(Method::POST, "/api/chats/abc/messages"));
        assert!(ok(Method::DELETE, "/api/chats/abc"));
        // Photos come from the phone's file input, so phones may send and view them.
        assert!(ok(Method::GET, "/api/chats/abc/images/def"));
        assert!(ok(Method::GET, "/api/notes"));
        assert!(ok(Method::PATCH, "/api/notes/note-1"));
        assert!(ok(Method::DELETE, "/api/notes/note-1"));
        assert!(ok(Method::GET, "/api/settings"));
        assert!(ok(Method::GET, "/api/library/search"));
        assert!(ok(Method::POST, "/api/documents"));
        assert!(ok(Method::PUT, "/api/maps/here"));
        assert!(ok(Method::PATCH, "/api/maps/pins/x"));
        assert!(ok(
            Method::GET,
            "/library/files/essentials/originals/army-atp-4-02-11.pdf"
        ));
        assert!(ok(Method::GET, "/library/original/usda-guide-4"));
        assert!(!ok(Method::POST, "/library/original/usda-guide-4"));
        assert!(!ok(Method::GET, "/libraryx/files"));
        assert!(ok(Method::GET, "/maps/region.pmtiles"));

        assert!(!ok(Method::POST, "/api/quit"));
        assert!(!ok(Method::GET, "/api/lock"));
        assert!(!ok(Method::POST, "/api/lock/unlock"));
        assert!(!ok(Method::POST, "/api/lock/lock"));
        assert!(!ok(Method::PUT, "/api/lock/settings"));
        assert!(!ok(Method::PUT, "/api/settings"));
        assert!(!ok(Method::POST, "/api/models/switch"));
        assert!(!ok(Method::GET, "/api/lan"));
        assert!(!ok(Method::PUT, "/api/lan"));
        assert!(!ok(Method::POST, "/api/lan/pairing"));
        assert!(!ok(Method::DELETE, "/api/lan/devices/x"));
        assert!(!ok(Method::POST, "/api/library/search"));
        assert!(!ok(Method::GET, "/api/chatsx"));
        assert!(!ok(Method::GET, "/api/notesx"));
        assert!(!ok(Method::GET, "/api/transcribe"));
        assert!(ok(Method::POST, "/api/transcribe"));
        assert!(!ok(Method::POST, "/api/transcribe/x"));
        assert!(!ok(Method::GET, "/api/unknown"));
    }

    #[test]
    fn lan_hosts_and_origins_are_exact() {
        let with = |name: &'static str, v: &'static str| {
            let mut h = HeaderMap::new();
            h.insert(name, HeaderValue::from_static(v));
            h
        };
        assert!(host_is(
            &with("host", "192.168.1.20:47474"),
            "192.168.1.20:47474"
        ));
        assert!(!host_is(
            &with("host", "192.168.1.20"),
            "192.168.1.20:47474"
        ));
        assert!(!host_is(
            &with("host", "evil.test:47474"),
            "192.168.1.20:47474"
        ));
        let o = "http://192.168.1.20:47474";
        assert!(same_origin_lan(
            &with("origin", "http://192.168.1.20:47474"),
            o
        ));
        assert!(!same_origin_lan(
            &with("origin", "http://127.0.0.1:47474"),
            o
        ));
        assert!(!same_origin_lan(
            &with("origin", "http://192.168.1.20:47475"),
            o
        ));
        assert!(!same_origin_lan(&HeaderMap::new(), o));
        assert!(same_origin_lan(&with("sec-fetch-site", "same-origin"), o));
    }

    #[test]
    fn reads_cookie_among_others() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; prepstick_session=tok; b=2"),
        );
        assert_eq!(cookie_token(&h), Some("tok"));
    }
}
