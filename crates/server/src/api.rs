//! JSON endpoints from docs/api.md (everything except the chat streams).

use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use prepstick_common::{ControlEvent, EngineState, Settings};
use prepstick_library::{Article, DocumentInfo, PackInfo, SearchHit};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::db::{self, Chat, Message};
use crate::error::{ApiError, ApiJson, ApiQuery, ApiResult};
use crate::lan::Client;
use crate::library_backend::LibraryBackend;
use crate::state::AppState;

type S = State<Arc<AppState>>;

pub const MAX_UPLOAD_BYTES: u64 = 50 * 1024 * 1024;
const DOC_EXTENSIONS: &[&str] = &["pdf", "txt", "md"];

/// Run a library call on a blocking thread. A panic inside the library becomes a 500.
pub(crate) async fn lib_call<T, F>(state: &AppState, f: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce(&dyn LibraryBackend) -> anyhow::Result<T> + Send + 'static,
{
    let Some(lib) = state.library.clone() else {
        return Err(library_missing(state));
    };
    tokio::task::spawn_blocking(move || f(lib.as_ref()))
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::from)
}

fn library_missing(state: &AppState) -> ApiError {
    ApiError::library_unavailable(format!(
        "The library could not be opened{}.",
        state
            .library_error
            .as_deref()
            .map(|e| format!(": {e}"))
            .unwrap_or_default()
    ))
}

// ---------- status and lifecycle ----------

pub async fn status(State(state): S, Extension(client): Extension<Client>) -> Json<Value> {
    let engine = state.engine.borrow().clone();
    let models: Vec<_> = state
        .manifest
        .as_ref()
        .map(|m| {
            m.runnable(state.host_tier)
                .filter(|e| e.tier.has_chat_model())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let packs: Vec<PackInfo> = if state.library.is_some() {
        lib_call(&state, |l| l.packs()).await.unwrap_or_default()
    } else {
        Vec::new()
    };
    Json(json!({
        "product": prepstick_common::PRODUCT_NAME,
        "version": env!("CARGO_PKG_VERSION"),
        "offline": true,
        "engine": engine,
        "host": state.host,
        "host_tier": state.host_tier,
        "active_model": state.active_model(),
        "models": models,
        "library": {
            "packs": packs,
            "available": state.library.is_some(),
            "error": state.library_error,
            "search": crate::hybrid::status(&state),
        },
        "profile_warning": state.profile_warning,
        "stick": {
            "version": state.stick.info.version,
            "built": state.stick.info.built,
        },
        "updates_found": state.stick.updates_found,
        "maps": crate::maps_api::status(&state),
        "lan": crate::lan_api::status_brief(&state, &client),
        "lock": crate::lock_api::status_brief(&state),
        "speech": match &state.speech {
            Some(s) => json!({ "available": true, "engine": s.state() }),
            None => json!({ "available": false }),
        },
    }))
}

/// `document.visibilityState` of the page that sent the heartbeat, or `closing` from
/// its `pagehide` handler.
#[derive(Deserialize, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    #[default]
    Visible,
    Hidden,
    Closing,
}

#[derive(Deserialize, Default)]
pub struct Heartbeat {
    #[serde(default)]
    pub visibility: Visibility,
}

/// Push the quit deadline out. A hidden page gets the long timeout, because browsers
/// slow its timers to about one a minute (Chrome) or stop them; a visible or closing
/// page gets the short one, so closing the tab still quits soon.
/// A paired phone's heartbeat sets its own deadline, so a phone closing its tab never
/// shortens the computer's (see `docs/decisions/2026-11-14-lan-allow-list.md`).
pub async fn heartbeat(
    State(state): S,
    Extension(client): Extension<Client>,
    body: Option<ApiJson<Heartbeat>>,
) -> StatusCode {
    let visibility = body.map(|ApiJson(b)| b.visibility).unwrap_or_default();
    let timeout = match visibility {
        Visibility::Hidden => state.hidden_heartbeat_timeout,
        Visibility::Visible | Visibility::Closing => state.heartbeat_timeout,
    };
    let deadline = Instant::now() + timeout;
    match client {
        Client::Phone { device_id } => state.lan.heartbeat(&device_id, deadline),
        Client::Local => {
            if let Ok(mut h) = state.heartbeat_deadline.lock() {
                *h = Some(deadline);
            }
        }
    }
    StatusCode::NO_CONTENT
}

pub async fn quit(State(state): S) -> StatusCode {
    state.send_quit();
    StatusCode::ACCEPTED
}

// ---------- chats ----------

#[derive(Deserialize, Default)]
pub struct NewChat {
    pub title: Option<String>,
}

#[derive(Deserialize)]
pub struct Rename {
    pub title: String,
}

pub async fn list_chats(State(state): S) -> ApiResult<Json<Vec<Chat>>> {
    Ok(Json(state.db.call(db::list_chats).await?))
}

pub async fn create_chat(State(state): S, body: Option<ApiJson<NewChat>>) -> ApiResult<Json<Chat>> {
    let title = body
        .and_then(|ApiJson(b)| b.title)
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| db::DEFAULT_TITLE.to_string());
    Ok(Json(
        state.db.call(move |c| db::create_chat(c, &title)).await?,
    ))
}

pub async fn rename_chat(
    State(state): S,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<Rename>,
) -> ApiResult<Json<Chat>> {
    let title = body.title.trim().to_string();
    if title.is_empty() {
        return Err(ApiError::bad_request("The title cannot be empty."));
    }
    state
        .db
        .call(move |c| db::rename_chat(c, &id, &title))
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("No chat with that id."))
}

pub async fn delete_chat(State(state): S, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let cid = id.clone();
    if state.db.call(move |c| db::delete_chat(c, &cid)).await? {
        let dir = state.data.dir.clone();
        let _ = tokio::task::spawn_blocking(move || crate::images::delete_chat(&dir, &id)).await;
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("No chat with that id."))
    }
}

pub async fn list_messages(
    State(state): S,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Message>>> {
    let (chat, msgs) = state
        .db
        .call(move |c| Ok((db::get_chat(c, &id)?, db::list_messages(c, &id)?)))
        .await?;
    if chat.is_none() {
        return Err(ApiError::not_found("No chat with that id."));
    }
    Ok(Json(msgs))
}

/// `GET /api/chats/{id}/images/{image}`: a stored chat photo (JPEG).
pub async fn chat_image(
    State(state): S,
    Path((chat_id, image_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    if crate::images::image_path(&state.data.dir, &chat_id, &image_id).is_none() {
        return Err(ApiError::not_found("No photo with that id."));
    }
    let dir = state.data.dir.clone();
    let db = Arc::clone(&state.db);
    let bytes = tokio::task::spawn_blocking(move || {
        db.with_key(|key| crate::images::load(&dir, &chat_id, &image_id, key))
    })
    .await
    .map_err(ApiError::internal)??
    .map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ApiError::not_found("No photo with that id."),
        _ => ApiError::internal(e),
    })?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "image/jpeg"),
            // Never kept in the host browser's cache: the cache is on the host's disk
            // and the photo may be sealed on the stick.
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        bytes,
    )
        .into_response())
}

// ---------- settings and models ----------

pub async fn get_settings(State(state): S) -> Json<Settings> {
    Json(state.settings())
}

async fn save_settings(state: &Arc<AppState>, settings: Settings) -> ApiResult<()> {
    let path = state.data.settings();
    let to_save = settings.clone();
    tokio::task::spawn_blocking(move || to_save.save(&path))
        .await
        .map_err(ApiError::internal)?
        .map_err(ApiError::internal)?;
    if let Ok(mut s) = state.settings.lock() {
        *s = settings;
    }
    Ok(())
}

pub async fn put_settings(
    State(state): S,
    ApiJson(settings): ApiJson<Settings>,
) -> ApiResult<Json<Settings>> {
    // Check the model only when it changes: a stick that saved the Large model on a
    // strong computer must still save other settings on a weaker one.
    if let Some(id) = &settings.model_id
        && state.settings().model_id.as_ref() != Some(id)
        && state.runnable_model(id).is_none()
    {
        return Err(ApiError::bad_request(
            "This computer cannot run that model.",
        ));
    }
    save_settings(&state, settings.clone()).await?;
    if let Some(lib) = state.library.as_ref().and_then(|l| l.hybrid()) {
        let mut cfg = lib.hybrid_config();
        cfg.enabled = settings.hybrid_search;
        lib.set_hybrid_config(cfg);
    }
    Ok(Json(settings))
}

#[derive(Deserialize)]
pub struct Switch {
    pub model_id: String,
}

pub async fn switch_model(
    State(state): S,
    ApiJson(body): ApiJson<Switch>,
) -> ApiResult<StatusCode> {
    if state.runnable_model(&body.model_id).is_none() {
        return Err(ApiError::bad_request(
            "Unknown model, or too large for this computer.",
        ));
    }
    let mut settings = state.settings();
    settings.model_id = Some(body.model_id.clone());
    save_settings(&state, settings).await?;
    state
        .control
        .send(ControlEvent::SwitchModel {
            model_id: body.model_id,
        })
        .await
        .map_err(ApiError::internal)?;
    Ok(StatusCode::ACCEPTED)
}

// ---------- library ----------

#[derive(Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
    pub limit: Option<usize>,
}

/// A search hit plus its article's browse category (for the UI result list).
#[derive(serde::Serialize)]
pub struct SearchHitOut {
    #[serde(flatten)]
    pub hit: SearchHit,
    pub category: Option<String>,
}

pub async fn search(
    State(state): S,
    ApiQuery(q): ApiQuery<SearchQuery>,
) -> ApiResult<Json<Vec<SearchHitOut>>> {
    let query = q.q.unwrap_or_default().trim().to_string();
    if query.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let limit = q.limit.unwrap_or(20).clamp(1, 50);
    Ok(Json(
        lib_call(&state, move |l| {
            let hits = l.search(&query, limit)?;
            let mut cats = std::collections::HashMap::new();
            let mut out = Vec::with_capacity(hits.len());
            for hit in hits {
                if !cats.contains_key(&hit.article_id) {
                    let c = l.article_category(&hit.article_id).unwrap_or(None);
                    cats.insert(hit.article_id.clone(), c);
                }
                let category = cats[&hit.article_id].clone();
                out.push(SearchHitOut { hit, category });
            }
            Ok(out)
        })
        .await?,
    ))
}

/// An article plus where it sits in the browse index (for the reader's breadcrumb).
#[derive(serde::Serialize)]
pub struct ArticleOut {
    #[serde(flatten)]
    pub article: Article,
    pub category: Option<String>,
    /// "library" or "documents".
    pub origin: &'static str,
}

pub async fn article(State(state): S, Path(id): Path<String>) -> ApiResult<Json<ArticleOut>> {
    lib_call(&state, move |l| {
        let Some(article) = l.read_article(&id)? else {
            return Ok(None);
        };
        let category = l.article_category(&id).unwrap_or(None);
        let origin = if id.starts_with(prepstick_library::DOC_PREFIX) {
            "documents"
        } else {
            "library"
        };
        Ok(Some(ArticleOut {
            article,
            category,
            origin,
        }))
    })
    .await?
    .map(Json)
    .ok_or_else(|| ApiError::not_found("No article with that id."))
}

pub async fn packs(State(state): S) -> ApiResult<Json<Vec<PackInfo>>> {
    Ok(Json(lib_call(&state, |l| l.packs()).await?))
}

// ---------- documents ----------

pub async fn list_documents(State(state): S) -> ApiResult<Json<Vec<DocumentInfo>>> {
    Ok(Json(lib_call(&state, |l| l.list_documents()).await?))
}

/// Keep a plain, safe file name; never a path.
fn clean_file_name(raw: &str) -> Option<String> {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim_start_matches('.').trim().to_string();
    (!cleaned.is_empty()).then_some(cleaned)
}

fn extension(name: &str) -> Option<String> {
    FsPath::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
}

/// `name.pdf`, then `name (2).pdf`, ... until free.
fn free_path(dir: &FsPath, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let path = FsPath::new(name);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let ext = path.extension().and_then(|s| s.to_str());
    (2..)
        .map(|n| match ext {
            Some(e) => dir.join(format!("{stem} ({n}).{e}")),
            None => dir.join(format!("{stem} ({n})")),
        })
        .find(|p| !p.exists())
        .expect("free file name")
}

fn too_large() -> ApiError {
    ApiError::new(
        StatusCode::PAYLOAD_TOO_LARGE,
        "too_large",
        "Files can be up to 50 MB.",
    )
}

pub async fn upload_document(
    State(state): S,
    mut multipart: Multipart,
) -> ApiResult<Json<DocumentInfo>> {
    if state.library.is_none() {
        return Err(library_missing(&state));
    }
    let mut field = loop {
        match multipart.next_field().await {
            Ok(Some(f)) if f.name() == Some("file") => break f,
            Ok(Some(_)) => continue,
            Ok(None) => return Err(ApiError::bad_request("Add a file in the \"file\" field.")),
            Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => return Err(too_large()),
            Err(e) => {
                return Err(ApiError::bad_request(format!(
                    "Could not read the upload: {e}"
                )));
            }
        }
    };
    let name = field
        .file_name()
        .and_then(clean_file_name)
        .ok_or_else(|| ApiError::bad_request("The file needs a name."))?;
    if !extension(&name).is_some_and(|e| DOC_EXTENSIONS.contains(&e.as_str())) {
        return Err(ApiError::new(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "unsupported_type",
            "Prep Stick can add PDF, .txt, and .md files.",
        ));
    }

    let _lock = state.documents_lock.lock().await;
    let dir = state.data.documents();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(ApiError::internal)?;
    let tmp = dir.join(format!(".upload-{}", uuid::Uuid::new_v4().simple()));
    let result = async {
        use tokio::io::AsyncWriteExt;
        let mut file = tokio::fs::File::create(&tmp)
            .await
            .map_err(ApiError::internal)?;
        let mut total: u64 = 0;
        loop {
            match field.chunk().await {
                Ok(Some(bytes)) => {
                    total += bytes.len() as u64;
                    if total > MAX_UPLOAD_BYTES {
                        return Err(too_large());
                    }
                    file.write_all(&bytes).await.map_err(ApiError::internal)?;
                }
                Ok(None) => break,
                Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => return Err(too_large()),
                Err(e) => {
                    return Err(ApiError::bad_request(format!(
                        "Could not read the upload: {e}"
                    )));
                }
            }
        }
        if total == 0 {
            return Err(ApiError::bad_request("The file is empty."));
        }
        file.sync_all().await.map_err(ApiError::internal)?;
        Ok(())
    }
    .await;
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    let dest = free_path(&dir, &name);
    tokio::fs::rename(&tmp, &dest)
        .await
        .map_err(ApiError::internal)?;
    let indexed = dest.clone();
    match lib_call(&state, move |l| l.add_document(&indexed)).await {
        Ok(info) => {
            crate::hybrid::embed_documents(&state);
            Ok(Json(info))
        }
        Err(e) => {
            let _ = tokio::fs::remove_file(&dest).await;
            Err(e)
        }
    }
}

pub async fn delete_document(State(state): S, Path(id): Path<String>) -> ApiResult<StatusCode> {
    let _lock = state.documents_lock.lock().await;
    let lookup = id.clone();
    let doc = lib_call(&state, move |l| {
        Ok(l.list_documents()?.into_iter().find(|d| d.id == lookup))
    })
    .await?
    .ok_or_else(|| ApiError::not_found("No document with that id."))?;
    lib_call(&state, move |l| l.remove_document(&id)).await?;
    if let Some(name) = clean_file_name(&doc.file_name) {
        let path = state.data.documents().join(name);
        if let Err(e) = tokio::fs::remove_file(&path).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(ApiError::internal(e));
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------- about ----------

pub async fn about(State(state): S) -> ApiResult<Json<Value>> {
    let licenses_dir = state.paths.licenses();
    let library_md = state.paths.library_licenses();
    let paths = state.paths.clone();
    let (licenses, md) = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&licenses_dir) {
            let mut files: Vec<_> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect();
            files.sort();
            for p in files {
                let Ok(text) = std::fs::read_to_string(&p) else {
                    continue;
                };
                let name = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_string();
                let license = license_title(&text);
                out.push(json!({ "name": name, "license": license, "text": text }));
            }
        }
        let mut md = std::fs::read_to_string(&library_md).unwrap_or_default();
        for pack in addon_pack_lists(&paths) {
            if !md.is_empty() && !md.ends_with('\n') {
                md.push('\n');
            }
            if !md.is_empty() {
                md.push('\n');
            }
            md.push_str(&pack);
        }
        (out, md)
    })
    .await
    .map_err(ApiError::internal)?;
    Ok(Json(
        json!({ "licenses": licenses, "library_licenses_md": md }),
    ))
}

/// A pack list larger than this (Full Wikipedia's) shows only the part above its
/// article table on the About page.
const ABOUT_PACK_LIST_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// The credits of each add-on pack on the stick: `library/LICENSES-<pack>.md` for every
/// pack but essentials whose index file is present, sorted by pack id. Each list
/// travels in its pack's add-on, so a stick lists only the packs it holds. The
/// essentials pack's own list (only for a very large pack) is named by LICENSES.md.
fn addon_pack_lists(paths: &prepstick_common::StickPaths) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(paths.library()) else {
        return Vec::new();
    };
    let mut lists: Vec<(String, std::path::PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name
                .strip_prefix("LICENSES-")?
                .strip_suffix(".md")?
                .to_string();
            (!id.is_empty()
                && id != prepstick_library::build::REQUIRED_PACK
                && !name.starts_with("._"))
            .then(|| (id, e.path()))
        })
        .filter(|(id, _)| paths.library_pack_index(id).is_file())
        .collect();
    lists.sort();
    lists
        .into_iter()
        .filter_map(|(_, p)| read_pack_list(&p))
        .collect()
}

/// A pack list, or only the part above its article table when it is very large.
fn read_pack_list(p: &std::path::Path) -> Option<String> {
    use std::io::BufRead;
    let len = std::fs::metadata(p).ok()?.len();
    if len <= ABOUT_PACK_LIST_MAX_BYTES {
        return std::fs::read_to_string(p).ok();
    }
    let mut head = String::new();
    for line in std::io::BufReader::new(std::fs::File::open(p).ok()?).lines() {
        let line = line.ok()?;
        if line.trim_end() == prepstick_library::build::ARTICLE_TABLE_HEADER
            || head.len() as u64 > ABOUT_PACK_LIST_MAX_BYTES
        {
            break;
        }
        head.push_str(&line);
        head.push('\n');
    }
    Some(head)
}

/// A license file's title: its first line with a letter or digit in it, so rule lines
/// like "=====" are skipped. A trailing colon is dropped.
fn license_title(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|l| l.chars().any(char::is_alphanumeric))
        .unwrap_or_default()
        .trim_end_matches(':')
        .to_string()
}

pub async fn not_found() -> Response {
    ApiError::not_found("No such endpoint.").into_response()
}

/// True when the engine can take a chat request.
pub fn engine_ready(state: &AppState) -> Result<(String, String), ApiError> {
    if !state.host_tier.has_chat_model() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "no_model",
            "This computer does not have enough memory for the chat model, so chat is off. You can still browse and search the library.",
        ));
    }
    match &*state.engine.borrow() {
        EngineState::Ready {
            model_id, base_url, ..
        } => Ok((model_id.clone(), base_url.clone())),
        EngineState::NoModel => Err(no_model()),
        _ => Err(ApiError::new(
            StatusCode::CONFLICT,
            "engine_not_ready",
            "The model is not ready yet.",
        )),
    }
}

/// True when the running engine has a vision projector (photos can be sent).
pub fn engine_vision(state: &AppState) -> bool {
    matches!(
        &*state.engine.borrow(),
        EngineState::Ready { vision: true, .. }
    )
}

fn no_model() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "no_model",
        "This stick has no chat model, so chat is off. You can still browse and search the library.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn license_title_skips_rule_lines() {
        let llvm = "==========\nThe LLVM Project is under the Apache License v2.0 with LLVM Exceptions:\n==========\n";
        assert_eq!(
            license_title(llvm),
            "The LLVM Project is under the Apache License v2.0 with LLVM Exceptions"
        );
        assert_eq!(
            license_title("\n   Apache License\n  Version 2.0\n"),
            "Apache License"
        );
        assert_eq!(license_title("---\n***\n\nMIT License\n"), "MIT License");
        assert_eq!(license_title("====\n"), "");
    }

    #[test]
    fn file_names_are_cleaned() {
        assert_eq!(
            clean_file_name("../../etc/passwd").as_deref(),
            Some("passwd")
        );
        assert_eq!(
            clean_file_name("C:\\x\\a:b.pdf").as_deref(),
            Some("a_b.pdf")
        );
        assert_eq!(clean_file_name(".."), None);
        assert_eq!(
            clean_file_name(".hidden.txt").as_deref(),
            Some("hidden.txt")
        );
    }
}
