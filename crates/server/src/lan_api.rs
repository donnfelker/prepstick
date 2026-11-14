//! Phone access endpoints (docs/api.md "Phone access"). `/api/lan*` is for the computer
//! only; `/api/pair` answers only on the LAN listener.

use std::net::Ipv4Addr;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{ApiError, ApiJson, ApiResult};
use crate::lan::{COOKIE_MAX_AGE_SECS, Client, DEVICE_COOKIE, Listener};
use crate::state::AppState;

type S = State<Arc<AppState>>;

fn computer_only(client: &Client) -> ApiResult<()> {
    if client.is_phone() {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "computer_only",
            "This can only be done on the computer running Prep Stick.",
        ));
    }
    Ok(())
}

pub async fn get_lan(
    State(state): S,
    Extension(client): Extension<Client>,
) -> ApiResult<Json<Value>> {
    computer_only(&client)?;
    Ok(Json(state.lan.status()))
}

#[derive(Deserialize)]
pub struct PutLan {
    pub enabled: bool,
    pub address: Option<Ipv4Addr>,
}

pub async fn put_lan(
    State(state): S,
    Extension(client): Extension<Client>,
    ApiJson(body): ApiJson<PutLan>,
) -> ApiResult<Json<Value>> {
    computer_only(&client)?;
    if body.enabled {
        state.lan.enable(&state, body.address).await?;
    } else {
        state.lan.disable().await;
    }
    Ok(Json(state.lan.status()))
}

pub async fn new_code(
    State(state): S,
    Extension(client): Extension<Client>,
) -> ApiResult<Json<Value>> {
    computer_only(&client)?;
    state.lan.new_code()?;
    Ok(Json(state.lan.status()))
}

pub async fn cancel_code(
    State(state): S,
    Extension(client): Extension<Client>,
) -> ApiResult<Json<Value>> {
    computer_only(&client)?;
    state.lan.clear_code(Some("cancelled"));
    Ok(Json(state.lan.status()))
}

pub async fn revoke(
    State(state): S,
    Extension(client): Extension<Client>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    computer_only(&client)?;
    if state.lan.revoke(&id) {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("No paired phone with that id."))
    }
}

#[derive(Deserialize)]
pub struct PairBody {
    pub code: String,
    pub name: Option<String>,
}

/// A phone enters the code shown on the computer. Sets the device cookie.
pub async fn pair(
    State(state): S,
    Extension(listener): Extension<Listener>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<PairBody>,
) -> ApiResult<Response> {
    if listener != Listener::Lan {
        return Err(ApiError::not_found("Pairing is only for phones."));
    }
    let ua = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let (token, device) = state.lan.pair(&body.code, body.name.as_deref(), ua)?;
    let cookie = format!(
        "{DEVICE_COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={COOKIE_MAX_AGE_SECS}"
    );
    let mut resp = Json(json!({ "device": device })).into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).map_err(ApiError::internal)?,
    );
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

/// The `lan` block of `/api/status`.
pub fn status_brief(state: &AppState, client: &Client) -> Value {
    let enabled = state.lan.active_addr().is_some();
    match client {
        Client::Local => json!({
            "enabled": enabled,
            "url": state.lan.active_addr().map(|a| format!("http://{a}/")),
            "client": "computer",
            "device": null,
        }),
        Client::Phone { device_id } => json!({
            "enabled": enabled,
            "client": "phone",
            "device": state.lan.device(device_id),
        }),
    }
}
