//! Session token, cookie, and Host header checks (docs/api.md, "Session and security").

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};

use crate::error::ApiError;
use crate::state::AppState;

pub const COOKIE: &str = "prepstick_session";
pub const TOKEN_HEADER: &str = "x-prepstick-token";

const NOT_AUTHORIZED_PAGE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Prep Stick</title></head><body style=\"font-family: system-ui, sans-serif; padding: 2rem\"><h1>Open Prep Stick from its launcher</h1><p>This page only works when Prep Stick opens it for you. Double-click the Prep Stick launcher on the stick to start it again.</p></body></html>";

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
        return ApiError::new(
            StatusCode::FORBIDDEN,
            "bad_host",
            "Requests must use 127.0.0.1 or localhost.",
        )
        .into_response();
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
    let ok = headers
        .get(TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| ct_eq(v.as_bytes(), token))
        || cookie_token(headers).is_some_and(|v| ct_eq(v.as_bytes(), token));
    if !ok {
        return unauthorized(&path);
    }

    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    resp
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
    fn reads_cookie_among_others() {
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("a=1; prepstick_session=tok; b=2"),
        );
        assert_eq!(cookie_token(&h), Some("tok"));
    }
}
