//! Passphrase lock routes (docs/api.md "Passphrase lock"), the 423 gate in front of
//! chats, notes and pins, and the auto-lock timer. All `/api/lock*` routes are
//! computer only (not in `auth::lan_allowed`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::State;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::error::{ApiError, ApiJson, ApiResult};
use crate::state::AppState;
use crate::vault::{self, LockMeta, VaultError};

type S = State<Arc<AppState>>;

/// Auto-lock choices offered in Settings, in minutes. 0 is never.
pub const AUTO_LOCK_CHOICES: &[u32] = &[0, 5, 15, 30, 60];
pub const DEFAULT_AUTO_LOCK_MINUTES: u32 = 15;

#[derive(Serialize)]
pub struct LockStatus {
    pub enabled: bool,
    pub locked: bool,
    /// `null` when no passphrase is set.
    pub auto_lock_minutes: Option<u32>,
    pub auto_lock_choices: &'static [u32],
    pub min_passphrase_chars: usize,
}

pub fn lock_status(state: &AppState) -> LockStatus {
    let meta = state.db.lock_meta();
    let (enabled, locked) = state.db.lock_state();
    LockStatus {
        enabled,
        locked,
        auto_lock_minutes: meta.map(|m| m.auto_lock_minutes),
        auto_lock_choices: AUTO_LOCK_CHOICES,
        min_passphrase_chars: vault::MIN_PASSPHRASE_CHARS,
    }
}

/// `status.lock` for every client (phones need `locked` to show their lock screen).
pub fn status_brief(state: &AppState) -> serde_json::Value {
    let (enabled, locked) = state.db.lock_state();
    serde_json::json!({ "enabled": enabled, "locked": locked })
}

// ---------- gate and activity ----------

/// Routes whose data is sealed: `423 locked` while locked.
fn needs_unlock(path: &str) -> bool {
    let under = |prefix: &str| {
        path == prefix
            || path
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    under("/api/chats")
        // Dictation goes into a chat, so it waits for the unlock too.
        || path == "/api/transcribe"
        || under("/api/notes")
        || under("/api/maps/pins")
        || path == "/api/maps/here"
}

/// Requests the page makes on its own timers. They do not count as use, so they do not
/// hold off the auto-lock.
fn is_background(method: &Method, path: &str) -> bool {
    matches!(
        (method.as_str(), path),
        ("GET", "/api/status")
            | ("POST", "/api/heartbeat")
            | ("GET", "/api/lock")
            | ("GET", "/api/lan")
    )
}

/// Called by the guard for every authenticated API request, computer or phone. Counts
/// it as use, and refuses sealed routes while locked.
pub fn gate(state: &AppState, method: &Method, path: &str) -> Option<Response> {
    if !(path.starts_with("/api/") || path.starts_with("/maps/")) {
        return None;
    }
    if !is_background(method, path) {
        state.touch();
    }
    if needs_unlock(path) && state.db.is_locked() {
        return Some(ApiError::locked().into_response());
    }
    None
}

/// Lock when nobody has used Prep Stick for the auto-lock time and no answer is being
/// written. Runs for the life of the server.
pub async fn watch_idle(state: Arc<AppState>) {
    let tick =
        (state.auto_lock_minute / 4).clamp(Duration::from_millis(20), Duration::from_secs(5));
    let mut interval = tokio::time::interval(tick);
    loop {
        interval.tick().await;
        let Some(meta) = state.db.lock_meta() else {
            continue;
        };
        if meta.auto_lock_minutes == 0 || state.db.is_locked() || !state.tasks.is_empty() {
            continue;
        }
        let idle = state.idle_for();
        if idle >= state.auto_lock_minute * meta.auto_lock_minutes && state.db.lock() {
            tracing::info!(
                "locked after {} minute(s) without use",
                meta.auto_lock_minutes
            );
        }
    }
}

// ---------- routes ----------

#[derive(Deserialize)]
pub struct SetupBody {
    pub passphrase: String,
    pub auto_lock_minutes: Option<u32>,
}

#[derive(Deserialize)]
pub struct PassphraseBody {
    pub passphrase: String,
}

#[derive(Deserialize)]
pub struct ChangeBody {
    pub passphrase: String,
    pub new_passphrase: String,
}

#[derive(Deserialize)]
pub struct SettingsBody {
    pub auto_lock_minutes: u32,
}

fn wrong_passphrase() -> ApiError {
    ApiError::new(
        StatusCode::FORBIDDEN,
        "wrong_passphrase",
        "That passphrase is not right.",
    )
}

fn vault_error(e: VaultError) -> ApiError {
    match e {
        VaultError::WrongPassphrase => wrong_passphrase(),
        other => ApiError::internal(other),
    }
}

fn no_lock() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "no_lock", "No passphrase is set.")
}

fn check_choice(minutes: u32) -> ApiResult<()> {
    if AUTO_LOCK_CHOICES.contains(&minutes) {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "Auto-lock can be 0 (never), 5, 15, 30 or 60 minutes.",
        ))
    }
}

/// Run slow key work (Argon2id) off the async threads.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, VaultError> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(ApiError::internal)?
        .map_err(vault_error)
}

pub async fn get(State(state): S) -> Json<LockStatus> {
    Json(lock_status(&state))
}

/// Set a passphrase: seal existing chats, notes and pins. Stays unlocked.
pub async fn setup(
    State(state): S,
    ApiJson(body): ApiJson<SetupBody>,
) -> ApiResult<Json<LockStatus>> {
    let passphrase = Zeroizing::new(body.passphrase);
    vault::check_new_passphrase(&passphrase).map_err(ApiError::bad_request)?;
    let minutes = body.auto_lock_minutes.unwrap_or(DEFAULT_AUTO_LOCK_MINUTES);
    check_choice(minutes)?;
    let _ops = state.lock_ops.lock().await;
    if state.db.lock_meta().is_some() {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "lock_set",
            "A passphrase is already set. Change or remove it instead.",
        ));
    }
    let kdf = state.lock_kdf;
    let (meta, key) = blocking(move || vault::create(&passphrase, kdf, minutes)).await?;
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || db.enable_lock(meta, key))
        .await
        .map_err(ApiError::internal)??;
    crate::maps_api::reseal_pins(&state).await?;
    seal_photos(&state).await?;
    state.touch();
    tracing::info!("passphrase lock set");
    Ok(Json(lock_status(&state)))
}

async fn check_passphrase(
    state: &AppState,
    passphrase: Zeroizing<String>,
) -> ApiResult<(LockMeta, vault::DataKey)> {
    let meta = state.db.lock_meta().ok_or_else(no_lock)?;
    let m = meta.clone();
    let key = blocking(move || vault::unlock(&m, &passphrase)).await?;
    Ok((meta, key))
}

pub async fn unlock(
    State(state): S,
    ApiJson(body): ApiJson<PassphraseBody>,
) -> ApiResult<Json<LockStatus>> {
    let passphrase = Zeroizing::new(body.passphrase);
    let _ops = state.lock_ops.lock().await;
    let (_, key) = check_passphrase(&state, passphrase).await?;
    state.db.set_key(key)?;
    state.touch();
    // A pins file left plain by a stick pulled while the lock was set or removed.
    crate::maps_api::reseal_pins(&state).await?;
    seal_photos(&state).await?;
    tracing::info!("unlocked");
    Ok(Json(lock_status(&state)))
}

pub async fn lock_now(State(state): S) -> ApiResult<Json<LockStatus>> {
    if state.db.lock_meta().is_none() {
        return Err(no_lock());
    }
    if state.db.lock() {
        tracing::info!("locked");
    }
    Ok(Json(lock_status(&state)))
}

/// New passphrase: re-wrap the same data key. The data is not rewritten.
pub async fn change(
    State(state): S,
    ApiJson(body): ApiJson<ChangeBody>,
) -> ApiResult<Json<LockStatus>> {
    let old = Zeroizing::new(body.passphrase);
    let new = Zeroizing::new(body.new_passphrase);
    vault::check_new_passphrase(&new).map_err(ApiError::bad_request)?;
    let _ops = state.lock_ops.lock().await;
    let meta = state.db.lock_meta().ok_or_else(no_lock)?;
    let kdf = state.lock_kdf;
    let (next, key) = blocking(move || vault::rewrap(&meta, &old, &new, kdf)).await?;
    state.db.update_meta(&next)?;
    state.db.set_key(key)?;
    state.touch();
    tracing::info!("passphrase changed");
    Ok(Json(lock_status(&state)))
}

/// Seal every chat photo still stored plain (lock just set, or a stick pulled mid-change).
async fn seal_photos(state: &Arc<AppState>) -> ApiResult<()> {
    let db = Arc::clone(&state.db);
    let dir = state.data.dir.clone();
    let n = tokio::task::spawn_blocking(move || {
        db.with_key(|key| match key {
            Some(k) => crate::images::seal_all(&dir, k),
            None => Ok(0),
        })
    })
    .await
    .map_err(ApiError::internal)??
    .map_err(ApiError::internal)?;
    if n > 0 {
        tracing::info!("sealed {n} chat photos");
    }
    Ok(())
}

/// Before the passphrase is removed: store chat photos as plain JPEGs again.
async fn unseal_photos(state: &Arc<AppState>) -> ApiResult<()> {
    let db = Arc::clone(&state.db);
    let dir = state.data.dir.clone();
    tokio::task::spawn_blocking(move || {
        db.with_key(|key| match key {
            Some(k) => crate::images::unseal_all(&dir, k),
            None => Ok(0),
        })
    })
    .await
    .map_err(ApiError::internal)??
    .map_err(ApiError::internal)?;
    Ok(())
}

/// Remove the passphrase: store chats, notes and pins as plain text again.
pub async fn remove(
    State(state): S,
    ApiJson(body): ApiJson<PassphraseBody>,
) -> ApiResult<Json<LockStatus>> {
    let passphrase = Zeroizing::new(body.passphrase);
    let _ops = state.lock_ops.lock().await;
    let (_, key) = check_passphrase(&state, passphrase).await?;
    state.db.set_key(key)?;
    // Pins first: if the stick is pulled between the two steps, a plain pins file with
    // the lock still set is read fine and sealed again at the next unlock.
    crate::maps_api::unseal_pins(&state).await?;
    unseal_photos(&state).await?;
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || db.disable_lock())
        .await
        .map_err(ApiError::internal)??;
    state.touch();
    tracing::info!("passphrase lock removed");
    Ok(Json(lock_status(&state)))
}

pub async fn put_settings(
    State(state): S,
    ApiJson(body): ApiJson<SettingsBody>,
) -> ApiResult<Json<LockStatus>> {
    check_choice(body.auto_lock_minutes)?;
    let _ops = state.lock_ops.lock().await;
    let mut meta = state.db.lock_meta().ok_or_else(no_lock)?;
    if state.db.is_locked() {
        return Err(ApiError::locked());
    }
    meta.auto_lock_minutes = body.auto_lock_minutes;
    state.db.update_meta(&meta)?;
    Ok(Json(lock_status(&state)))
}

impl AppState {
    /// Count now as use (holds off the auto-lock).
    pub fn touch(&self) {
        if let Ok(mut t) = self.last_activity.lock() {
            *t = Instant::now();
        }
    }

    pub fn idle_for(&self) -> Duration {
        self.last_activity
            .lock()
            .map(|t| t.elapsed())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_routes_and_background_requests() {
        assert!(needs_unlock("/api/chats"));
        assert!(needs_unlock("/api/chats/x/messages"));
        assert!(needs_unlock("/api/notes/n"));
        assert!(needs_unlock("/api/maps/pins"));
        assert!(needs_unlock("/api/maps/here"));
        assert!(!needs_unlock("/api/maps/places"));
        assert!(!needs_unlock("/api/chatsx"));
        assert!(!needs_unlock("/api/documents"));
        assert!(!needs_unlock("/api/lock"));
        assert!(is_background(&Method::GET, "/api/status"));
        assert!(is_background(&Method::POST, "/api/heartbeat"));
        assert!(!is_background(&Method::GET, "/api/chats"));
    }
}
