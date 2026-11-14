//! Notes: plain text the user writes, stored on the stick in `data/prepstick.sqlite`
//! (docs/api.md "Notes"). Sealed with the chats when the passphrase lock is set.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::db::{self, Note, NoteInfo};
use crate::error::{ApiError, ApiJson, ApiQuery, ApiResult};
use crate::state::AppState;

type S = State<Arc<AppState>>;

pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_BODY_CHARS: usize = 200_000;

#[derive(Deserialize, Default)]
pub struct ListQuery {
    pub q: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct NoteBody {
    pub title: Option<String>,
    pub body: Option<String>,
}

/// One line, no control characters, trimmed, at most [`MAX_TITLE_CHARS`].
fn clean_title(t: &str) -> ApiResult<String> {
    let t: String = t
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let t = t.trim();
    if t.chars().count() > MAX_TITLE_CHARS {
        return Err(ApiError::bad_request(format!(
            "A note title can be up to {MAX_TITLE_CHARS} characters."
        )));
    }
    Ok(t.to_string())
}

fn check_body(b: &str) -> ApiResult<()> {
    if b.chars().count() > MAX_BODY_CHARS {
        return Err(ApiError::bad_request(format!(
            "A note can be up to {MAX_BODY_CHARS} characters."
        )));
    }
    Ok(())
}

pub async fn list(
    State(state): S,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> ApiResult<Json<Vec<NoteInfo>>> {
    let query = q.q.filter(|q| !q.trim().is_empty());
    Ok(Json(
        state
            .db
            .call(move |c| db::list_notes(c, query.as_deref()))
            .await?,
    ))
}

pub async fn create(State(state): S, body: Option<ApiJson<NoteBody>>) -> ApiResult<Json<Note>> {
    let body = body.map(|ApiJson(b)| b).unwrap_or_default();
    let title = clean_title(body.title.as_deref().unwrap_or(""))?;
    let title = if title.is_empty() {
        db::DEFAULT_NOTE_TITLE.to_string()
    } else {
        title
    };
    let text = body.body.unwrap_or_default();
    check_body(&text)?;
    Ok(Json(
        state
            .db
            .call(move |c| db::create_note(c, &title, &text))
            .await?,
    ))
}

pub async fn get(State(state): S, Path(id): Path<String>) -> ApiResult<Json<Note>> {
    state
        .db
        .call(move |c| db::get_note(c, &id))
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("No note with that id."))
}

pub async fn update(
    State(state): S,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<NoteBody>,
) -> ApiResult<Json<Note>> {
    let title = match body.title.as_deref() {
        Some(t) => {
            let t = clean_title(t)?;
            Some(if t.is_empty() {
                db::DEFAULT_NOTE_TITLE.to_string()
            } else {
                t
            })
        }
        None => None,
    };
    if let Some(b) = &body.body {
        check_body(b)?;
    }
    let text = body.body;
    state
        .db
        .call(move |c| db::update_note(c, &id, title.as_deref(), text.as_deref()))
        .await?
        .map(Json)
        .ok_or_else(|| ApiError::not_found("No note with that id."))
}

pub async fn delete(State(state): S, Path(id): Path<String>) -> ApiResult<StatusCode> {
    if state.db.call(move |c| db::delete_note(c, &id)).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("No note with that id."))
    }
}
