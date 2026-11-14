//! Original source files and pictures kept in library packs (docs/api.md "Library
//! originals"; `docs/decisions/2026-11-14-library-originals-and-images.md`).
//!
//! - `GET /library/files/<pack>/originals/<file>.pdf` and
//!   `GET /library/files/<pack>/images/<file>`: the file from
//!   `library/packs/<pack>-<date>/`, with byte ranges (the browser's PDF viewer reads
//!   large files in ranges).
//! - `GET /library/original/<article id>?p=<passage>`: `303 See Other` to the
//!   article's PDF at `#page=N`, the page that passage starts on.
//!
//! Both sit behind the session guard like every other route. Paths are never joined
//! from raw input: the pack must be one in the index, the path must pass
//! `prepstick_library::build::pack_file_ok` (one folder, a plain file name, an allowed
//! type), and the file must be a regular file, not a symlink.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::api::lib_call;
use crate::maps_api::{RangeSpec, parse_range};
use crate::state::AppState;

type S = State<Arc<AppState>>;

/// Bytes read per chunk when streaming a file.
const CHUNK: usize = 256 * 1024;

/// Content type for a pack file, by extension (only the allowed types).
pub fn content_type(path: &str) -> Option<&'static str> {
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

fn page(status: StatusCode, title: &str, text: &str) -> Response {
    let body = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Prep Stick</title></head>\
         <body style=\"font-family: system-ui, sans-serif; padding: 2rem; max-width: 40rem\"><h1>{title}</h1><p>{text}</p></body></html>"
    );
    (status, Html(body)).into_response()
}

fn not_found() -> Response {
    page(
        StatusCode::NOT_FOUND,
        "Not on this stick",
        "This file is not on the stick. Go back to Prep Stick and open the article again.",
    )
}

/// The file for `pack` and `rel`, if both are valid and it exists as a regular file.
async fn locate(state: &AppState, pack: String, rel: String) -> Option<PathBuf> {
    if pack.is_empty()
        || !pack
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        || !prepstick_library::build::pack_file_ok(&rel)
    {
        return None;
    }
    let packs = lib_call(state, |l| l.packs()).await.ok()?;
    let p = packs.into_iter().find(|p| p.id == pack)?;
    let root = state.paths.library_packs();
    let path = root.join(format!("{}-{}", p.id, p.date)).join(&rel);
    let meta = tokio::fs::symlink_metadata(&path).await.ok()?;
    if !meta.is_file() {
        return None;
    }
    // Belt and braces: the resolved file is still under library/packs.
    let real = tokio::fs::canonicalize(&path).await.ok()?;
    let real_root = tokio::fs::canonicalize(&root).await.ok()?;
    real.starts_with(&real_root).then_some(path)
}

/// `GET /library/files/{pack}/{*path}`
pub async fn file(
    State(state): S,
    Path((pack, rel)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let Some(ctype) = content_type(&rel) else {
        return not_found();
    };
    let name = rel.rsplit('/').next().unwrap_or("file").to_string();
    let Some(path) = locate(&state, pack, rel).await else {
        return not_found();
    };
    serve(&path, &name, ctype, &headers).await
}

/// Stream a file with one byte range at most, like the map tiles.
async fn serve(path: &std::path::Path, name: &str, ctype: &str, headers: &HeaderMap) -> Response {
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) => m,
        Err(_) => return not_found(),
    };
    let len = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let etag = format!("\"{len:x}-{mtime:x}\"");
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == etag))
    {
        let mut r = StatusCode::NOT_MODIFIED.into_response();
        if let Ok(v) = HeaderValue::from_str(&etag) {
            r.headers_mut().insert(header::ETAG, v);
        }
        return r;
    }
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
    let mut f = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return not_found(),
    };
    if start > 0 && f.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return not_found();
    }
    let body = Body::from_stream(async_stream::stream! {
        let mut left = count;
        let mut buf = vec![0u8; CHUNK];
        while left > 0 {
            let want = (left as usize).min(CHUNK);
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
    // File names are plain ASCII (pack_file_ok), so they need no escaping.
    let mut b = axum::http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, ctype)
        .header(header::CONTENT_LENGTH, count)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::ETAG, etag)
        .header(
            header::CONTENT_DISPOSITION,
            format!("inline; filename=\"{name}\""),
        );
    if status == StatusCode::PARTIAL_CONTENT {
        b = b.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"));
    }
    b.body(body).unwrap_or_else(|_| not_found())
}

#[derive(Deserialize)]
pub struct OriginalQuery {
    /// Passage index; its page is where the PDF opens.
    pub p: Option<u32>,
}

/// `GET /library/original/{id}?p=<passage>`
pub async fn original(
    State(state): S,
    Path(id): Path<String>,
    Query(q): Query<OriginalQuery>,
) -> Response {
    let found = lib_call(&state, move |l| {
        let Some(o) = l.original(&id)? else {
            return Ok(None);
        };
        let page = match q.p {
            Some(p) => l.passage_page(&id, p)?,
            None => None,
        };
        Ok(Some((o, page)))
    })
    .await;
    match found {
        Ok(Some((o, page)))
            if o.kind == "pdf" && prepstick_library::build::pack_file_ok(&o.path) =>
        {
            let mut url = format!("/library/files/{}/{}", o.pack, o.path);
            if let Some(n) = page {
                url.push_str(&format!("#page={n}"));
            }
            let mut r = StatusCode::SEE_OTHER.into_response();
            if let Ok(v) = HeaderValue::from_str(&url) {
                r.headers_mut().insert(header::LOCATION, v);
            }
            r.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            r
        }
        Ok(_) => page(
            StatusCode::NOT_FOUND,
            "No original on this stick",
            "This article has no original file on the stick. Its text is in the Prep Stick reader.",
        ),
        Err(_) => page(
            StatusCode::SERVICE_UNAVAILABLE,
            "The library is not available",
            "The library could not be opened. Go back to Prep Stick for details.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_types() {
        assert_eq!(content_type("originals/a.pdf"), Some("application/pdf"));
        assert_eq!(content_type("images/a.JPG"), Some("image/jpeg"));
        assert_eq!(content_type("images/a.webp"), Some("image/webp"));
        assert_eq!(content_type("images/a.svg"), None);
        assert_eq!(content_type("images/a.html"), None);
    }
}
