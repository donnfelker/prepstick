//! Session token, cookie, and Host header checks (docs/api.md, "Session and security").

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};

use crate::error::{ApiError, code_for};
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
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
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

pub async fn guard(State(state): State<Arc<AppState>>, req: Request, next: Next) -> Response {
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

    let resp = next.run(req).await;
    let mut resp = if path.starts_with("/api/") {
        json_error_body(resp).await
    } else {
        resp
    };
    add_security_headers(&mut resp);
    resp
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
