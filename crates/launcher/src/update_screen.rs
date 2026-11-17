//! The Update screen: a small Field Kit page the launcher serves on loopback before the
//! app starts, with its own session token. Two uses:
//!
//! - **Offer** (at start, any launcher): this stick's version, the update's, **Update**
//!   and **Not now**. Update runs the hand-off to the new launcher in the file.
//! - **Apply** (the new launcher, `--apply`): the plan, the space case and its choices,
//!   progress, and the result. Then Prep Stick starts and the page goes to it.
//! - **Install** (the digital edition, a launcher started outside a stick with a full
//!   update file beside it): pick an empty drive, check it, install, then the steps to
//!   start Prep Stick from it.
//!
//! The page polls `GET /api/state` and posts `POST /api/action`; both need the token
//! (`x-prepstick-token`), the Host must be this listener's, and a POST must come from
//! the page itself. Every response is `Cache-Control: no-store`. API: `docs/api.md`,
//! "Update screen".

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const PAGE: &str = include_str!("../assets/update.html");
const CSS: &str = include_str!("../assets/update.css");
const JS: &str = include_str!("../assets/update.js");
/// The fonts the page uses, from the UI's bundle (OFL; `packaging/licenses/`).
const FONTS: [(&str, &[u8]); 3] = [
    (
        "/fonts/barlow-400.woff2",
        include_bytes!("../assets/fonts/barlow-400.woff2"),
    ),
    (
        "/fonts/barlow-condensed-700.woff2",
        include_bytes!("../assets/fonts/barlow-condensed-700.woff2"),
    ),
    (
        "/fonts/jetbrains-mono-500.woff2",
        include_bytes!("../assets/fonts/jetbrains-mono-500.woff2"),
    ),
];
const TOKEN_HEADER: &str = "x-prepstick-token";
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// Version and date of the stick or of an update.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Release {
    pub version: String,
    pub date: Option<String>,
}

/// The update file shown on the screen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FileInfo {
    pub name: String,
    /// `stick`, `stick_updates` or `downloads`.
    pub location: String,
    pub bytes: u64,
    /// `update`, `repair`, `install` or `addon`.
    pub kind: String,
}

/// Everything the page draws. The page shows what `phase` says.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ScreenState {
    /// `offer`, `apply` or `install`.
    pub screen: String,
    /// offer: `offer`, `no_keys`, `addons`, `handing_off`, `failed`, `starting`.
    /// apply: `preparing`, `ready`, `running`, `done`, `failed`, `starting`.
    /// install: `no_keys`, `drives`, `preparing`, `ready`, `running`, `done`, `failed`,
    /// `closed`.
    pub phase: String,
    pub stick: Option<Release>,
    pub update: Option<Release>,
    pub file: Option<FileInfo>,
    pub free_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    /// `prepstick_apply::Progress` plus its label.
    pub progress: Option<serde_json::Value>,
    /// `prepstick_apply::Plan` and `Room`, plus the choices they were made with.
    pub plan: Option<serde_json::Value>,
    pub message: Option<String>,
    /// The page may offer Update again after fixing what `message` says.
    pub can_retry: bool,
    /// The page may offer "Start Prep Stick" (the stick is whole as it is).
    pub can_start: bool,
    pub outcome: Option<serde_json::Value>,
    /// Go here (the app, or the new launcher's own Update screen).
    pub next_url: Option<String>,
    /// Add-ons on the stick that its release does not list as compatible.
    pub addons_out_of_date: Vec<prepstick_apply::AddonNotice>,
    /// The app's theme setting: `dark` (also when empty), `light` or `system`.
    pub theme: String,
    /// Install screen: the removable drives found (`install_mode::Drive`).
    pub drives: Vec<serde_json::Value>,
    /// Install screen: the drive picked, by its mount point.
    pub target: Option<String>,
}

/// The theme setting in `settings` (`data/settings.json`), for [`ScreenState::theme`].
pub fn theme_from(settings: &std::path::Path) -> String {
    use prepstick_common::settings::{Settings, Theme};
    match Settings::load(settings).theme {
        Theme::Dark => "dark",
        Theme::Light => "light",
        Theme::System => "system",
    }
    .into()
}

/// What the user chose on the screen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ChoicesIn {
    #[serde(default)]
    pub leave_out: Vec<String>,
    /// `stick`, `folder` or `skip`.
    #[serde(default)]
    pub backup: Option<String>,
    #[serde(default)]
    pub backup_folder: Option<String>,
    #[serde(default)]
    pub agree_in_place: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    /// Offer: run the hand-off. Apply: run the update with these choices.
    Update {
        #[serde(default)]
        choices: ChoicesIn,
    },
    /// Offer: start Prep Stick as it is.
    NotNow,
    /// Apply: work the plan out again with these choices.
    Plan {
        #[serde(default)]
        choices: ChoicesIn,
    },
    /// Apply, case 3: delete one `backups/pre-update-*` folder.
    DeleteBackup { name: String },
    /// Apply, case 3: open the stick in the file manager. Install: open the drive.
    OpenStick,
    /// Install: install onto the drive mounted here.
    Pick { mount: String },
    /// Install: look for drives again.
    Refresh,
    /// Install: back to the list of drives.
    Back,
    /// Install: done; the launcher exits.
    Quit,
}

struct Shared {
    token: String,
    port: u16,
    state: Mutex<ScreenState>,
    actions: mpsc::Sender<Action>,
}

/// A running Update screen.
pub struct Screen {
    shared: Arc<Shared>,
    pub actions: mpsc::Receiver<Action>,
    pub url: String,
    stop: CancellationToken,
}

impl Screen {
    pub async fn start(initial: ScreenState) -> std::io::Result<Self> {
        let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await?;
        let port = listener.local_addr()?.port();
        let token = crate::app::session_token();
        let (tx, rx) = mpsc::channel(16);
        let shared = Arc::new(Shared {
            token: token.clone(),
            port,
            state: Mutex::new(initial),
            actions: tx,
        });
        let mut app = Router::new()
            .route("/", get(page))
            .route(
                "/update.css",
                get(|| async { asset(CSS, "text/css; charset=utf-8") }),
            )
            .route(
                "/update.js",
                get(|| async { asset(JS, "text/javascript; charset=utf-8") }),
            )
            .route("/api/state", get(state))
            .route("/api/action", post(action));
        for (path, bytes) in FONTS {
            app = app.route(
                path,
                get(move || async move {
                    ([(header::CONTENT_TYPE, "font/woff2")], bytes).into_response()
                }),
            );
        }
        let app = app
            .layer(axum::middleware::from_fn_with_state(shared.clone(), guard))
            .with_state(shared.clone());
        let stop = CancellationToken::new();
        let s = stop.clone();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move { s.cancelled().await })
                .await;
        });
        Ok(Self {
            shared,
            actions: rx,
            url: format!("http://127.0.0.1:{port}/?t={token}"),
            stop,
        })
    }

    /// Change the state the page sees.
    pub fn update(&self, f: impl FnOnce(&mut ScreenState)) {
        let mut s = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
    }

    /// A handle for progress callbacks on other threads.
    pub fn handle(&self) -> ScreenHandle {
        ScreenHandle(self.shared.clone())
    }

    /// Point the page at `url` and stop serving a little later, once it has gone there.
    pub fn redirect_then_stop(&self, url: String) {
        self.update(|s| {
            s.phase = "starting".into();
            s.next_url = Some(url);
        });
        let stop = self.stop.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(60)).await;
            stop.cancel();
        });
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

#[derive(Clone)]
pub struct ScreenHandle(Arc<Shared>);

impl ScreenHandle {
    pub fn update(&self, f: impl FnOnce(&mut ScreenState)) {
        let mut s = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut s);
    }
}

fn asset(body: &'static str, ty: &'static str) -> Response {
    ([(header::CONTENT_TYPE, ty)], body).into_response()
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn host_ok(headers: &HeaderMap, port: u16) -> bool {
    headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| {
            h == format!("127.0.0.1:{port}") || h.eq_ignore_ascii_case(&format!("localhost:{port}"))
        })
}

fn same_origin(headers: &HeaderMap, port: u16) -> bool {
    if let Some(o) = headers.get(header::ORIGIN) {
        return o.to_str().is_ok_and(|o| {
            o == format!("http://127.0.0.1:{port}")
                || o.eq_ignore_ascii_case(&format!("http://localhost:{port}"))
        });
    }
    headers
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == "same-origin")
}

async fn guard(State(sh): State<Arc<Shared>>, req: Request, next: Next) -> Response {
    let mut resp = if !host_ok(req.headers(), sh.port) {
        (StatusCode::FORBIDDEN, "wrong host").into_response()
    } else if req.uri().path().starts_with("/api/") {
        let token_ok = req
            .headers()
            .get(TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|t| ct_eq(t.as_bytes(), sh.token.as_bytes()));
        if !token_ok {
            (StatusCode::UNAUTHORIZED, "open this page from Prep Stick").into_response()
        } else if req.method() != Method::GET && !same_origin(req.headers(), sh.port) {
            (StatusCode::FORBIDDEN, "wrong origin").into_response()
        } else {
            next.run(req).await
        }
    } else {
        next.run(req).await
    };
    let h = resp.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    resp
}

#[derive(Deserialize)]
struct PageQuery {
    t: Option<String>,
}

async fn page(State(sh): State<Arc<Shared>>, Query(q): Query<PageQuery>) -> Response {
    let ok =
        q.t.as_deref()
            .is_some_and(|t| ct_eq(t.as_bytes(), sh.token.as_bytes()));
    if !ok {
        return (
            StatusCode::UNAUTHORIZED,
            Html(
                "<!doctype html><title>Prep Stick</title><p>Open Prep Stick from its launcher.</p>",
            ),
        )
            .into_response();
    }
    let theme = match sh
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .theme
        .as_str()
    {
        "light" => "light",
        "system" => "system",
        _ => "dark",
    };
    Html(PAGE.replacen(
        "<html lang=\"en\">",
        &format!("<html lang=\"en\" data-theme=\"{theme}\">"),
        1,
    ))
    .into_response()
}

async fn state(State(sh): State<Arc<Shared>>) -> Response {
    let s = sh.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
    axum::Json(s).into_response()
}

async fn action(State(sh): State<Arc<Shared>>, axum::Json(a): axum::Json<Action>) -> Response {
    match sh.actions.try_send(a) {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "busy").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get_text(url: &str, token: Option<&str>) -> (u16, String, HeaderMap) {
        let c = reqwest::Client::new();
        let mut r = c.get(url);
        if let Some(t) = token {
            r = r.header(TOKEN_HEADER, t);
        }
        let resp = r.send().await.unwrap();
        let status = resp.status().as_u16();
        let headers = resp.headers().clone();
        (status, resp.text().await.unwrap(), headers)
    }

    #[tokio::test]
    async fn serves_the_page_with_the_token_only() {
        let mut screen = Screen::start(ScreenState {
            screen: "offer".into(),
            phase: "offer".into(),
            ..ScreenState::default()
        })
        .await
        .unwrap();
        let base = screen.url.split("/?").next().unwrap().to_string();
        let token = screen.url.split("t=").nth(1).unwrap().to_string();

        let (s, body, h) = get_text(&screen.url, None).await;
        assert_eq!(s, 200);
        assert!(body.contains("update.js"));
        assert_eq!(h.get(header::CACHE_CONTROL).unwrap(), "no-store");
        assert!(h.get(header::CONTENT_SECURITY_POLICY).is_some());
        // Night unless the setting says otherwise; the fonts come from here.
        assert!(body.contains(r#"<html lang="en" data-theme="dark">"#));
        screen.update(|s| s.theme = "light".into());
        let (_, body, _) = get_text(&screen.url, None).await;
        assert!(body.contains(r#"data-theme="light""#));
        let r = reqwest::get(format!("{base}/fonts/barlow-400.woff2"))
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 200);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "font/woff2");
        assert!(r.bytes().await.unwrap().starts_with(b"wOF2"));
        let (s, _, _) = get_text(&format!("{base}/?t=wrong"), None).await;
        assert_eq!(s, 401);
        let (s, _, _) = get_text(&format!("{base}/api/state"), None).await;
        assert_eq!(s, 401);
        let (s, body, h) = get_text(&format!("{base}/api/state"), Some(&token)).await;
        assert_eq!(s, 200, "{body}");
        assert!(body.contains("\"phase\":\"offer\""));
        assert_eq!(h.get(header::CACHE_CONTROL).unwrap(), "no-store");

        // A POST from the page itself is accepted; from elsewhere it is not.
        let c = reqwest::Client::new();
        let r = c
            .post(format!("{base}/api/action"))
            .header(TOKEN_HEADER, &token)
            .header(header::ORIGIN, base.as_str())
            .json(&serde_json::json!({"action": "not_now"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 202);
        assert_eq!(screen.actions.recv().await.unwrap(), Action::NotNow);
        let r = c
            .post(format!("{base}/api/action"))
            .header(TOKEN_HEADER, &token)
            .header(header::ORIGIN, "http://127.0.0.1:1")
            .json(&serde_json::json!({"action": "not_now"}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 403);

        // The choices come through.
        let r = c
            .post(format!("{base}/api/action"))
            .header(TOKEN_HEADER, &token)
            .header(header::ORIGIN, base.as_str())
            .json(&serde_json::json!({"action": "update", "choices": {"leave_out": ["wikipedia-full"], "agree_in_place": true}}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 202);
        let Action::Update { choices } = screen.actions.recv().await.unwrap() else {
            panic!("update")
        };
        assert_eq!(choices.leave_out, vec!["wikipedia-full".to_string()]);
        assert!(choices.agree_in_place);
    }

    #[test]
    fn assets_follow_the_rules() {
        for (name, text) in [("html", PAGE), ("css", CSS), ("js", JS)] {
            for bad in ["http://", "https://", "@import", "fonts.googleapis"] {
                assert!(!text.contains(bad), "{name} has {bad}");
            }
            assert!(
                !text.contains('\u{2014}') && !text.contains('\u{2013}'),
                "{name} has a dash"
            );
        }
        assert!(!PAGE.contains("<script>"), "no inline script (CSP)");
        assert!(!PAGE.contains("style="), "no inline styles (CSP)");
    }
}
