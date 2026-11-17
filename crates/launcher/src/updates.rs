//! Update files at start (`docs/plans/2026-11-15-stick-updater.md`, U1 and U2).
//!
//! - The stick's version: `VERSION` at the stick root, else this binary's own.
//! - The journal: an update a stop left behind is finished from its staged files, or
//!   handed to the update file again when staging was incomplete.
//! - The scan: update files on the stick and in Downloads are found and checked (headers
//!   only), logged, and listed in `/api/status`.
//! - The offer: the Update screen (Update / Not now); Update runs the hand-off to the new
//!   launcher in the file (`prepstick_update::hand_off`), which applies it (`--apply`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use prepstick_apply::JournalState;
use prepstick_common::{StickInfo, StickPaths, UpdateFound};
use prepstick_update::{Action, HandOff, Keys, Scan, UpdateFile, Version, find_updates};

use crate::update_screen::{FileInfo, Release, Screen, ScreenState};

/// Set by the launcher that runs the hand-off: where the new launcher writes the address
/// of its Update screen, so the page already open can go there.
pub const ENV_URL_FILE: &str = "PREPSTICK_UPDATE_URL_FILE";
/// Set by the launcher that runs the hand-off: the user already pressed Update.
pub const ENV_CONFIRMED: &str = "PREPSTICK_UPDATE_CONFIRMED";
/// `<data>/update-seen.json`: update files (by `body_sha256`) applied or declined as a
/// Repair, so a file left in Downloads is not offered as a Repair at every start.
pub const SEEN_FILE: &str = "update-seen.json";
pub const MSG_JOURNAL: &str = "An update did not finish. Run it again to finish it.";
/// Longer than this and start-up goes on without the scan (a slow Downloads folder, or
/// the computer asking permission to read it).
pub const SCAN_TIMEOUT: Duration = Duration::from_secs(5);

/// The stick's version and build date, falling back to this binary's (dev runs).
pub fn stick_info(paths: &StickPaths) -> StickInfo {
    StickInfo::load(
        &paths.version_file(),
        env!("CARGO_PKG_VERSION"),
        Some(env!("PREPSTICK_BUILD_DATE")),
    )
}

/// The page shown when an update did not finish (Field Kit, self-contained: it opens from
/// a file, so it carries its own styles and loads nothing).
pub fn journal_page() -> String {
    notice_page(
        "Update // Not finished",
        "Prep Stick did not start",
        MSG_JOURNAL,
        "Leave the update file in this computer's Downloads folder or on the stick, then start Prep Stick again. You can close this tab.",
        true,
    )
}

/// The page shown when an update that did not finish was finished at start, and the
/// launcher it replaced must be started again.
pub fn finished_page() -> String {
    notice_page(
        "Update // Finished",
        "Start Prep Stick again",
        MSG_FINISHED,
        "Double-click the launcher for this computer on the stick. You can close this tab.",
        false,
    )
}

fn notice_page(label: &str, title: &str, text: &str, muted: &str, stop: bool) -> String {
    let corner = if stop { "var(--danger)" } else { "var(--text)" };
    let label_color = if stop { "var(--danger)" } else { "var(--dim)" };
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>Prep Stick: update</title>
<style>
  :root {{ --ground:#141512; --panel:#1c1d19; --line:#33342d; --text:#ecebe2; --muted:#a3a396; --dim:#8a8a7c; --danger:#ff6b5b; }}
  @media (prefers-color-scheme: light) {{
    :root {{ --ground:#dcdcc6; --panel:#e9e9d8; --line:#b9b9a2; --text:#1b1c18; --muted:#4d4e44; --dim:#5d5e53; --danger:#b3261e; }}
  }}
  body {{ margin:0; background:var(--ground); color:var(--text); font:17px/1.6 Barlow, "Segoe UI", system-ui, sans-serif; }}
  main {{ max-width:640px; margin:12vh auto; padding:0 16px; }}
  .panel {{ position:relative; background:var(--panel); border:1px solid var(--line); border-radius:2px; padding:28px 28px 20px; }}
  .c {{ position:absolute; width:16px; height:16px; border-color:{corner}; border-style:solid; }}
  .tl {{ top:-1px; left:-1px; border-width:2px 0 0 2px; }} .tr {{ top:-1px; right:-1px; border-width:2px 2px 0 0; }}
  .bl {{ bottom:-1px; left:-1px; border-width:0 0 2px 2px; }} .br {{ bottom:-1px; right:-1px; border-width:0 2px 2px 0; }}
  .label {{ font:500 12px/1.4 "JetBrains Mono", ui-monospace, Menlo, Consolas, monospace; letter-spacing:.14em; text-transform:uppercase; color:{label_color}; margin:0 0 10px; }}
  h1 {{ font:700 40px/1 "Barlow Condensed", "Arial Narrow", sans-serif; text-transform:uppercase; letter-spacing:.02em; margin:0 0 16px; }}
  p {{ margin:0 0 12px; }} .muted {{ color:var(--muted); }}
</style>
</head>
<body>
<main>
  <div class="panel" role="{role}">
    <span class="c tl"></span><span class="c tr"></span><span class="c bl"></span><span class="c br"></span>
    <p class="label">{label}</p>
    <h1>{title}</h1>
    <p>{text}</p>
    <p class="muted">{muted}</p>
  </div>
</main>
</body>
</html>
"#,
        role = if stop { "alert" } else { "status" },
    )
}

/// Write [`journal_page`] to a new file in `dir` and return its path.
pub fn write_journal_page(dir: &Path) -> std::io::Result<PathBuf> {
    write_notice_page(dir, &journal_page())
}

/// Write `html` to a new file in `dir` and return its path.
pub fn write_notice_page(dir: &Path, html: &str) -> std::io::Result<PathBuf> {
    let mut rnd = [0u8; 6];
    rand::fill(&mut rnd);
    let path = dir.join(format!(
        "prepstick-update-not-finished-{}.html",
        hex::encode(rnd)
    ));
    std::fs::write(&path, html)?;
    Ok(path)
}

/// `/api/status` rows for a scan.
pub fn rows(scan: &Scan) -> Vec<UpdateFound> {
    scan.found
        .iter()
        .map(|f| UpdateFound {
            file: f.file_name(),
            location: f.location.as_str().into(),
            version: f.header.as_ref().map(|h| h.version.clone()),
            released: f.header.as_ref().map(|h| h.released.clone()),
            kind: f.header.as_ref().map(|h| h.kind.as_str().to_string()),
            action: f.action.code().to_string(),
            message: f.action.message().map(str::to_string),
        })
        .collect()
}

/// Log what was found: one line per file, plus what would be offered.
pub fn log_scan(scan: &Scan) {
    for f in &scan.found {
        let version = f.header.as_ref().map_or("?", |h| h.version.as_str());
        match &f.action {
            Action::Refused(code, msg) => tracing::warn!(
                file = %f.path.display(),
                version,
                code = code.as_str(),
                "update file not offered: {msg}"
            ),
            a => {
                tracing::info!(file = %f.path.display(), version, action = a.code(), "update file found")
            }
        }
    }
    if let Some(full) = scan.full() {
        tracing::info!(
            file = %full.path.display(),
            action = full.action.code(),
            "update file offered"
        );
    }
}

/// The computer's Downloads folder, if it has one.
pub fn downloads_dir() -> Option<PathBuf> {
    directories::UserDirs::new().and_then(|u| u.download_dir().map(Path::to_path_buf))
}

/// Find update files on the stick and in `downloads`, with the keys in this binary.
pub fn scan(paths: &StickPaths, info: &StickInfo, downloads: Option<&Path>) -> Scan {
    let Ok(stick) = info.version.parse::<Version>() else {
        tracing::warn!(
            "the stick version {:?} is not semver; not looking for update files",
            info.version
        );
        return Scan::default();
    };
    let keys = Keys::embedded();
    if keys.is_empty() {
        tracing::info!("this build has no update keys; update files are listed but can't be read");
    }
    find_updates(&paths.root, downloads, &stick, &keys)
}

/// [`scan`] at start, in the background, logged; `None` when it fails or takes longer
/// than [`SCAN_TIMEOUT`].
pub async fn scan_at_start(paths: &StickPaths, info: &StickInfo) -> Option<Scan> {
    let (paths, info) = (paths.clone(), info.clone());
    let task = tokio::task::spawn_blocking(move || {
        let scan = scan(&paths, &info, downloads_dir().as_deref());
        log_scan(&scan);
        scan
    });
    match tokio::time::timeout(SCAN_TIMEOUT, task).await {
        Ok(Ok(scan)) => Some(scan),
        Ok(Err(e)) => {
            tracing::warn!("update scan failed: {e}");
            None
        }
        Err(_) => {
            tracing::warn!("update scan took too long; starting without it");
            None
        }
    }
}

/// Body hashes in `<data>/update-seen.json`.
pub fn seen(data_dir: &Path) -> BTreeSet<String> {
    std::fs::read(data_dir.join(SEEN_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Add `body_sha256` to `<data>/update-seen.json`.
pub fn mark_seen(data_dir: &Path, body_sha256: &str) {
    let mut s = seen(data_dir);
    if s.insert(body_sha256.to_string()) {
        let json = serde_json::to_vec(&s).expect("json");
        if let Err(e) = prepstick_apply::journal::write_atomic(&data_dir.join(SEEN_FILE), &json) {
            tracing::warn!("could not save {SEEN_FILE}: {e}");
        }
    }
}

/// What start-up does next.
pub enum Flow {
    /// Start Prep Stick. `Some` when the Update screen is open and should go to the app.
    Continue(Option<Screen>),
    /// Run the hand-off: the new launcher in the file applies it.
    HandOff(HandOff, Option<Screen>),
}

/// Open `url` in the browser or print it, as the launcher does for the app.
pub fn show(url: &str, no_browser: bool) {
    if no_browser {
        // Printed, not logged: the address carries a session token.
        println!("Open Prep Stick at {url}");
    } else if let Err(e) = open::that_detached(url) {
        tracing::warn!("could not open the browser: {e}");
        eprintln!("Open this address in your browser: {url}");
    }
}

fn notice_and_fail(no_browser: bool, why: &str) -> anyhow::Error {
    tracing::error!("{MSG_JOURNAL} ({why})");
    if !no_browser {
        match write_journal_page(&std::env::temp_dir()) {
            Ok(page) => show(&page.display().to_string(), false),
            Err(e) => tracing::warn!("could not write the notice page: {e}"),
        }
    }
    anyhow::anyhow!(MSG_JOURNAL)
}

/// The full update files on the stick and in Downloads whose signed body hash is
/// `body_sha256` (headers only; no keys needed).
fn find_by_body(
    paths: &StickPaths,
    downloads: Option<&Path>,
    body_sha256: &str,
) -> Option<PathBuf> {
    let mut dirs = vec![paths.root.clone(), paths.updates()];
    dirs.extend(downloads.map(Path::to_path_buf));
    dirs.iter()
        .flat_map(|d| prepstick_update::scan::list_update_files(d))
        .find(|p| UpdateFile::open(p).is_ok_and(|f| f.header.body_sha256 == body_sha256))
}

/// What start-up does after [`handle_journal`].
pub enum JournalFlow {
    /// No unfinished update.
    Nothing,
    /// An unfinished update was finished here; the launcher did not change, so this
    /// process starts Prep Stick (with the stick's new version and a new scan).
    Finished,
    /// An unfinished update was finished here and it replaced the launcher: this process
    /// is the old one, so it stops and asks the user to start Prep Stick again.
    Restart,
    /// Run the hand-off: the launcher in the update file finishes it.
    HandOff(HandOff),
}

/// The update file `update_file` (as recorded) or any file on the stick or in Downloads
/// with the signed body hash `body_sha256`.
fn file_for(paths: &StickPaths, update_file: Option<&str>, body_sha256: &str) -> Option<PathBuf> {
    let downloads = downloads_dir();
    update_file
        .map(PathBuf::from)
        .filter(|p| UpdateFile::open(p).is_ok_and(|f| f.header.body_sha256 == body_sha256))
        .or_else(|| find_by_body(paths, downloads.as_deref(), body_sha256))
}

/// The two journal fields every journal format keeps (`docs/update-file-format.md`,
/// "The update journal"), read from a journal this launcher can't otherwise read.
#[derive(serde::Deserialize)]
struct JournalProbe {
    body_sha256: Option<String>,
    update_file: Option<String>,
}

/// An update a stop left behind (`.update/journal.json`). Finished here when every file
/// was staged; handed to its update file when staging was incomplete or the journal is
/// one this launcher can't read (a later launcher wrote it); otherwise the notice page
/// and no start.
pub async fn handle_journal(
    paths: &StickPaths,
    data_dir: &Path,
    no_browser: bool,
) -> anyhow::Result<JournalFlow> {
    let root = paths.root.clone();
    let state = {
        let root = root.clone();
        tokio::task::spawn_blocking(move || prepstick_apply::journal::state(&root)).await?
    };
    let hand_off_to = async |file: Option<PathBuf>| -> anyhow::Result<JournalFlow> {
        let Some(file) = file else {
            return Err(notice_and_fail(no_browser, "the update file is not here"));
        };
        tracing::warn!(file = %file.display(), "an update did not finish; running it again");
        match run_hand_off_blocking(&file, &paths.root).await {
            Ok(h) => Ok(JournalFlow::HandOff(h)),
            Err(e) => Err(notice_and_fail(no_browser, &e.user_message())),
        }
    };
    match state {
        JournalState::None => {
            // Old files a Windows launcher held during the last update.
            let old = root.join(prepstick_apply::journal::OLD_DIR);
            if old.exists() {
                let _ = std::fs::remove_dir_all(&old);
            }
            Ok(JournalFlow::Nothing)
        }
        JournalState::Resumable(j) => {
            tracing::warn!(
                to = j.to,
                "an update did not finish; finishing it from the staged files"
            );
            let r = tokio::task::spawn_blocking(move || {
                prepstick_apply::resume(&root, &prepstick_apply::Hooks::default(), &|_| {})
            })
            .await?;
            match r {
                Ok(_) => {
                    tracing::info!("the update to {} is finished", j.to);
                    mark_seen(data_dir, &j.body_sha256);
                    let launcher = j.steps.iter().any(|s| {
                        prepstick_apply::journal::rank(&s.to)
                            == prepstick_apply::journal::RANK_LAUNCHER
                    });
                    if launcher {
                        finished_notice(no_browser);
                        Ok(JournalFlow::Restart)
                    } else {
                        Ok(JournalFlow::Finished)
                    }
                }
                Err(e) => Err(notice_and_fail(no_browser, &e.to_string())),
            }
        }
        JournalState::NeedsFile(j) => {
            hand_off_to(file_for(paths, j.update_file.as_deref(), &j.body_sha256)).await
        }
        JournalState::Unreadable(why) => {
            // A later launcher's journal: the launcher in its update file wrote it, so
            // that file can finish it.
            let probe = std::fs::read(paths.update_journal())
                .ok()
                .and_then(|b| serde_json::from_slice::<JournalProbe>(&b).ok());
            match probe.and_then(|p| p.body_sha256.map(|b| (b, p.update_file))) {
                Some((body, update_file)) => {
                    tracing::warn!("the unfinished update's journal is not readable here ({why})");
                    hand_off_to(file_for(paths, update_file.as_deref(), &body)).await
                }
                None => Err(notice_and_fail(no_browser, &why)),
            }
        }
    }
}

pub const MSG_FINISHED: &str =
    "The update that did not finish is done now. Start Prep Stick again to use it.";

/// Tell the user the update finished and Prep Stick must be started again.
fn finished_notice(no_browser: bool) {
    tracing::info!("{MSG_FINISHED}");
    if no_browser {
        println!("{MSG_FINISHED}");
        return;
    }
    match write_notice_page(&std::env::temp_dir(), &finished_page()) {
        Ok(page) => show(&page.display().to_string(), false),
        Err(e) => tracing::warn!("could not write the notice page: {e}"),
    }
}

async fn run_hand_off_blocking(
    file: &Path,
    root: &Path,
) -> Result<HandOff, prepstick_update::UpdateError> {
    let (file, root) = (file.to_path_buf(), root.to_path_buf());
    tokio::task::spawn_blocking(move || {
        prepstick_update::hand_off(
            &file,
            &root,
            &Keys::embedded(),
            &prepstick_update::this_platform(),
            &std::env::temp_dir(),
        )
    })
    .await
    .unwrap_or_else(|e| Err(prepstick_update::UpdateError::Io(std::io::Error::other(e))))
}

fn release(version: &str, date: Option<&str>) -> Release {
    Release {
        version: version.to_string(),
        date: date.map(str::to_string),
    }
}

/// The `<data>/update-seen.json` entry for "the out-of-date add-ons were shown for this
/// stick version" (the done page after an update, or Not now on the screen at start).
pub fn addons_seen_key(stick_version: &str) -> String {
    format!("addons-out-of-date:{stick_version}")
}

/// What the Update screen at start offers, by index into `scan.found`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    /// Nothing: start Prep Stick.
    Nothing,
    /// A full file: Update (or Repair, unless declined before) through the hand-off.
    Full(usize),
    /// A newer full file this build has no keys for: say so.
    NoKeys(usize),
    /// An add-on file: applied by this launcher, in this process.
    Addon(usize),
    /// No file, but add-ons on the stick are out of date and were not shown yet.
    AddonsOutOfDate,
}

/// Choose what to offer at start. In order: a full file, a newer full file this build
/// can't read, an add-on file not applied yet, then the out-of-date add-ons once per
/// stick version.
pub fn choose(
    scan: &Scan,
    seen: &BTreeSet<String>,
    stick_version: &str,
    addons_out_of_date: bool,
) -> Offer {
    let stick = stick_version.parse::<Version>().ok();
    let unseen = |i: usize| {
        !scan.found[i]
            .header
            .as_ref()
            .is_some_and(|h| seen.contains(&h.body_sha256))
    };
    if let Some(i) = scan.full
        && (scan.found[i].action != Action::Repair || unseen(i))
    {
        return Offer::Full(i);
    }
    let no_keys = scan.found.iter().position(|f| {
        f.action.code() == "no_keys"
            && f.header.as_ref().is_some_and(|h| {
                h.kind == prepstick_update::Kind::Full
                    && !seen.contains(&h.body_sha256)
                    && h.version.parse::<Version>().ok() > stick
            })
    });
    if let Some(i) = no_keys {
        return Offer::NoKeys(i);
    }
    if let Some(&i) = scan
        .addons
        .iter()
        .find(|&&i| scan.found[i].action == Action::Addon && unseen(i))
    {
        return Offer::Addon(i);
    }
    if addons_out_of_date && !seen.contains(&addons_seen_key(stick_version)) {
        return Offer::AddonsOutOfDate;
    }
    Offer::Nothing
}

/// The Update screen at start, when [`choose`] finds something to offer. Returns what
/// start-up does next.
pub async fn offer(
    paths: &StickPaths,
    scan: &Scan,
    info: &StickInfo,
    data_dir: &Path,
    no_browser: bool,
) -> anyhow::Result<Flow> {
    let seen = seen(data_dir);
    let stale = {
        let root = paths.root.clone();
        tokio::task::spawn_blocking(move || prepstick_apply::stick_addons_out_of_date(&root))
            .await
            .unwrap_or_default()
    };
    let choice = choose(scan, &seen, &info.version, !stale.is_empty());
    let (found, phase, kind) = match choice {
        Offer::Nothing => return Ok(Flow::Continue(None)),
        Offer::Full(i) => {
            let f = &scan.found[i];
            let kind = if f.action == Action::Repair {
                "repair"
            } else {
                "update"
            };
            (Some(f), "offer", kind)
        }
        Offer::NoKeys(i) => (Some(&scan.found[i]), "no_keys", "update"),
        Offer::Addon(i) => (Some(&scan.found[i]), "offer", "addon"),
        Offer::AddonsOutOfDate => (None, "addons", "addon"),
    };
    let header = found.and_then(|f| f.header.clone());
    let vol = prepstick_apply::Volume::info(&prepstick_apply::OsVolume, &paths.root).ok();
    let is_no_keys = matches!(choice, Offer::NoKeys(_));
    let screen = Screen::start(ScreenState {
        screen: "offer".into(),
        phase: phase.into(),
        stick: Some(release(&info.version, info.built.as_deref())),
        update: header
            .as_ref()
            .filter(|_| kind != "addon")
            .map(|h| release(&h.version, Some(&h.released))),
        file: found.map(|f| FileInfo {
            name: f.file_name(),
            location: f.location.as_str().into(),
            bytes: std::fs::metadata(&f.path).map_or(0, |m| m.len()),
            kind: kind.into(),
        }),
        free_bytes: vol.as_ref().map(|v| v.free),
        total_bytes: vol.as_ref().map(|v| v.total),
        message: is_no_keys.then(|| prepstick_update::error::MSG_NO_KEYS.to_string()),
        can_start: true,
        addons_out_of_date: stale,
        theme: crate::update_screen::theme_from(&data_dir.join("settings.json")),
        ..ScreenState::default()
    })
    .await
    .context("starting the Update screen")?;
    show(&screen.url, no_browser);
    let mut screen = screen;
    loop {
        let Some(action) = screen.actions.recv().await else {
            return Ok(Flow::Continue(Some(screen)));
        };
        match action {
            crate::update_screen::Action::NotNow => {
                tracing::info!("update not now; starting Prep Stick as it is");
                if let Some(h) = &header
                    && (kind == "repair" || is_no_keys)
                {
                    mark_seen(data_dir, &h.body_sha256);
                }
                if choice == Offer::AddonsOutOfDate {
                    mark_seen(data_dir, &addons_seen_key(&info.version));
                }
                screen.update(|s| s.phase = "starting".into());
                return Ok(Flow::Continue(Some(screen)));
            }
            crate::update_screen::Action::Update { .. } if kind == "addon" && found.is_some() => {
                // An add-on carries no launcher of its own: this launcher applies it.
                let file = found.expect("add-on file").path.clone();
                tracing::info!(file = %file.display(), "applying an add-on file");
                screen.update(|s| {
                    s.screen = "apply".into();
                    s.phase = "preparing".into();
                    s.message = None;
                });
                let applied = crate::apply_mode::apply_with_screen(
                    &mut screen,
                    &file,
                    &paths.root,
                    true,
                    std::sync::Arc::new(Keys::embedded()),
                )
                .await?;
                if let Some(b) = applied {
                    mark_seen(data_dir, &b);
                }
                return Ok(Flow::Continue(Some(screen)));
            }
            crate::update_screen::Action::Update { .. } if phase == "offer" => {
                let Some(f) = found else { continue };
                screen.update(|s| {
                    s.phase = "handing_off".into();
                    s.message = None;
                });
                match run_hand_off_blocking(&f.path, &paths.root).await {
                    Ok(h) => return Ok(Flow::HandOff(h, Some(screen))),
                    Err(e) => {
                        tracing::warn!("hand-off failed: {e}");
                        screen.update(|s| {
                            s.phase = "failed".into();
                            s.message = Some(e.user_message());
                            s.can_start = true;
                        });
                    }
                }
            }
            _ => {}
        }
    }
}

/// Run the new launcher from the hand-off and wait for it. The page already open (if
/// any) goes to the new launcher's own Update screen. When it ends, its temp folder is
/// deleted.
pub async fn run_hand_off(h: HandOff, screen: Option<Screen>) -> anyhow::Result<()> {
    let url_file = h.temp_dir.join("screen.url");
    let mut cmd = h.command();
    cmd.env(ENV_URL_FILE, &url_file);
    if screen.is_some() {
        cmd.env(ENV_CONFIRMED, "1");
    } else {
        cmd.env_remove(ENV_URL_FILE);
    }
    tracing::info!(program = %h.program.display(), "handing off to the new launcher");
    let mut child = cmd.spawn().context("starting the new launcher")?;
    if let Some(screen) = &screen {
        // Wait for its address; a launcher that does not write one opens its own tab.
        let mut url = None;
        for _ in 0..600 {
            if let Ok(u) = std::fs::read_to_string(&url_file)
                && !u.trim().is_empty()
            {
                url = Some(u.trim().to_string());
                break;
            }
            if child.try_wait().ok().flatten().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        match url {
            Some(u) => screen.redirect_then_stop(u),
            None => screen.update(|s| {
                s.phase = "handing_off".into();
                s.message = Some("The update opened in a new tab.".into());
            }),
        }
    }
    let status = tokio::task::spawn_blocking(move || child.wait())
        .await?
        .context("waiting for the new launcher")?;
    if let Err(e) = std::fs::remove_dir_all(&h.temp_dir) {
        tracing::warn!("could not delete {}: {e}", h.temp_dir.display());
    }
    drop(screen);
    if status.success() {
        Ok(())
    } else {
        anyhow::bail!("the new launcher stopped ({status})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn journal_at_start() {
        let dir = tempfile::tempdir().unwrap();
        let paths = StickPaths::new(dir.path());
        let data = dir.path().join("data");
        assert!(matches!(
            handle_journal(&paths, &data, true).await.unwrap(),
            JournalFlow::Nothing
        ));
        // A journal this launcher can't read stops the start (U1's notice).
        std::fs::create_dir_all(dir.path().join(".update")).unwrap();
        std::fs::write(paths.update_journal(), "{}").unwrap();
        let e = handle_journal(&paths, &data, true).await.err().unwrap();
        assert_eq!(e.to_string(), MSG_JOURNAL);
        // A later launcher's journal names its file; with the file gone, the notice.
        std::fs::write(
            paths.update_journal(),
            format!(
                r#"{{"format": 2, "body_sha256": "{}", "update_file": "/gone.prepstick-update"}}"#,
                "ab".repeat(32)
            ),
        )
        .unwrap();
        assert!(matches!(
            prepstick_apply::journal::state(dir.path()),
            JournalState::Unreadable(_)
        ));
        let e = handle_journal(&paths, &data, true).await.err().unwrap();
        assert_eq!(e.to_string(), MSG_JOURNAL);
        // A commit with every file staged is finished here, without the update file.
        std::fs::create_dir_all(dir.path().join(".update/staging/models")).unwrap();
        std::fs::write(dir.path().join(".update/staging/models/m.gguf"), "new").unwrap();
        std::fs::write(
            dir.path().join(".update/staging/VERSION"),
            "1.1.0\n2026-12-01\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("models")).unwrap();
        std::fs::write(dir.path().join("models/m.gguf"), "old").unwrap();
        std::fs::write(dir.path().join("VERSION"), "1.0.0\n2026-11-15\n").unwrap();
        let j = prepstick_apply::Journal {
            format: 1,
            from: Some("1.0.0".into()),
            to: "1.1.0".into(),
            kind: "full".into(),
            update_file: Some("/gone.prepstick-update".into()),
            body_sha256: "00".repeat(32),
            staging_complete: true,
            in_place: false,
            backup: None,
            leave_out: vec![],
            steps: ["models/m.gguf", "VERSION"]
                .iter()
                .map(|p| prepstick_apply::journal::Step {
                    to: p.to_string(),
                    bytes: 3,
                })
                .collect(),
            done: 0,
            committed: false,
            cleanup: vec![],
            delete_update_file: false,
        };
        prepstick_apply::journal::write(dir.path(), &j).unwrap();
        assert!(matches!(
            handle_journal(&paths, &data, true).await.unwrap(),
            JournalFlow::Finished
        ));
        // The finished update is not offered again.
        assert!(seen(&data).contains(&j.body_sha256));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("models/m.gguf")).unwrap(),
            "new"
        );
        assert_eq!(stick_info(&paths).version, "1.1.0");
        assert!(!dir.path().join(".update").exists());
        // Staging incomplete and no update file anywhere: the notice, no start.
        let mut j2 = j.clone();
        j2.staging_complete = false;
        prepstick_apply::journal::write(dir.path(), &j2).unwrap();
        assert!(handle_journal(&paths, &data, true).await.is_err());

        // A finished commit that replaced the launcher: this old process stops.
        std::fs::create_dir_all(dir.path().join(".update/staging/bin/linux-x64")).unwrap();
        std::fs::write(
            dir.path().join(".update/staging/bin/linux-x64/prepstick"),
            "new launcher",
        )
        .unwrap();
        let mut j3 = j.clone();
        j3.steps = vec![prepstick_apply::journal::Step {
            to: "bin/linux-x64/prepstick".into(),
            bytes: 12,
        }];
        prepstick_apply::journal::write(dir.path(), &j3).unwrap();
        assert!(matches!(
            handle_journal(&paths, &data, true).await.unwrap(),
            JournalFlow::Restart
        ));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("bin/linux-x64/prepstick")).unwrap(),
            "new launcher"
        );
    }

    #[test]
    fn finished_page_is_self_contained() {
        let html = finished_page();
        assert!(html.contains(MSG_FINISHED));
        for bad in ["<script", "<link", "http://", "https://", "@import", "url("] {
            assert!(!html.contains(bad), "{bad}");
        }
        assert!(!html.contains('\u{2014}') && !html.contains('\u{2013}'));
    }

    use prepstick_common::release::{AddonCompat, Component, Release, ReleaseFile, write_sums};
    use prepstick_update::Kind;
    use prepstick_update::builder::{BuildOptions, LauncherSource, build_update};
    use prepstick_update::test_keys;
    use sha2::{Digest, Sha256};

    fn sha(b: &[u8]) -> String {
        hex::encode(Sha256::digest(b))
    }

    fn component(
        id: &str,
        required: bool,
        version: Option<&str>,
        path: &str,
        data: &[u8],
    ) -> Component {
        Component {
            id: id.into(),
            required,
            title: None,
            version: version.map(str::to_string),
            files: vec![ReleaseFile {
                path: path.into(),
                sha256: sha(data),
                bytes: data.len() as u64,
            }],
        }
    }

    fn release(kind: &str, components: Vec<Component>, addons: Vec<AddonCompat>) -> Release {
        Release {
            schema: 1,
            kind: kind.into(),
            version: "1.1.0".into(),
            built: "2026-12-01".into(),
            min_stick_bytes: 1000,
            components,
            remove: vec![],
            model_replacements: Default::default(),
            addons,
            filesystem_features: vec![],
            extra: Default::default(),
        }
    }

    /// A 1.1.0 stick with one required component (`README.txt`).
    fn stick_1_1(root: &Path, addons: Vec<AddonCompat>, extra: Vec<Component>) {
        std::fs::create_dir_all(root.join("data")).unwrap();
        std::fs::write(root.join("README.txt"), b"readme").unwrap();
        std::fs::write(root.join("VERSION"), "1.1.0\n2026-12-01\n").unwrap();
        let mut comps = vec![component("app", true, None, "README.txt", b"readme")];
        comps.extend(extra);
        std::fs::write(
            root.join("release.json"),
            release("full", comps, addons).to_json(),
        )
        .unwrap();
        let sums = [("README.txt".to_string(), sha(b"readme"))].into();
        std::fs::write(root.join("SHA256SUMS"), write_sums(&sums)).unwrap();
    }

    /// An add-on file for `map-nc` 2026-12, signed and wrapped with test keys 1.
    fn addon_file(dir: &Path, data: &[u8]) -> PathBuf {
        let src = dir.join("addon-src");
        std::fs::create_dir_all(src.join("maps")).unwrap();
        std::fs::write(src.join("maps/region-nc.pmtiles"), data).unwrap();
        let r = release(
            "addon",
            vec![component(
                "map-nc",
                false,
                Some("2026-12"),
                "maps/region-nc.pmtiles",
                data,
            )],
            vec![],
        );
        std::fs::write(src.join("release.json"), r.to_json()).unwrap();
        let launcher = dir.join("launcher-bin");
        std::fs::write(&launcher, b"#!/bin/sh\n").unwrap();
        let mut o = BuildOptions::new("1.1.0");
        o.kind = Kind::Addon;
        o.components = vec!["map-nc".into()];
        o.chunk_size = 4096;
        o.min_stick_bytes = 1000;
        o.launchers = vec![LauncherSource {
            platform: prepstick_update::this_platform(),
            name: "prepstick".into(),
            source: launcher,
        }];
        o.signing = vec![(test_keys::signing_id(1), test_keys::signing(1))];
        o.recipients = vec![(test_keys::launcher_id(1), test_keys::launcher(1))];
        let out = dir.join("PrepStick-addon-map-nc-2026-12.prepstick-update");
        build_update(&src, &o, &out).unwrap();
        out
    }

    fn test_scan(root: &Path, downloads: Option<&Path>) -> Scan {
        find_updates(
            root,
            downloads,
            &"1.1.0".parse().unwrap(),
            &test_keys::keys(&[1], &[1]),
        )
    }

    #[test]
    fn choose_offers_an_add_on_file_then_out_of_date_add_ons_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("stick");
        let compat = vec![AddonCompat {
            component: "wikipedia-full".into(),
            versions: vec!["2026-12".into()],
            download: Some("PrepStick-addon-wikipedia-full-2026-12".into()),
            must_replace: false,
        }];
        let old_wiki = component(
            "wikipedia-full",
            false,
            Some("2026-06"),
            "library/index/wikipedia-full.sqlite",
            b"w",
        );
        stick_1_1(&root, compat, vec![old_wiki]);
        let stale = prepstick_apply::stick_addons_out_of_date(&root);
        assert_eq!(stale.len(), 1);
        assert_eq!(stale[0].component, "wikipedia-full");
        assert_eq!(stale[0].have, "2026-06");

        // No file: the out-of-date add-ons, until they were shown for this version.
        let mut seen = BTreeSet::new();
        let empty = test_scan(&root, None);
        assert_eq!(choose(&empty, &seen, "1.1.0", true), Offer::AddonsOutOfDate);
        assert_eq!(choose(&empty, &seen, "1.1.0", false), Offer::Nothing);
        seen.insert(addons_seen_key("1.1.0"));
        assert_eq!(choose(&empty, &seen, "1.1.0", true), Offer::Nothing);
        // A later stick version shows them again.
        assert_eq!(choose(&empty, &seen, "1.2.0", true), Offer::AddonsOutOfDate);

        // An add-on file in Downloads is offered until it is applied.
        let downloads = dir.path().join("Downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        let file = addon_file(&downloads, b"nc tiles");
        let scan = test_scan(&root, Some(&downloads));
        let Offer::Addon(i) = choose(&scan, &seen, "1.1.0", true) else {
            panic!("add-on offered")
        };
        assert_eq!(scan.found[i].path, file);
        let body = scan.found[i].header.as_ref().unwrap().body_sha256.clone();
        seen.insert(body);
        assert_eq!(choose(&scan, &seen, "1.1.0", true), Offer::Nothing);
    }

    #[tokio::test]
    async fn an_add_on_file_is_applied_by_this_launcher() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("stick");
        stick_1_1(
            &root,
            vec![AddonCompat {
                component: "map-nc".into(),
                versions: vec!["2026-12".into()],
                download: None,
                must_replace: false,
            }],
            vec![],
        );
        let file = addon_file(dir.path(), b"nc tiles");
        let mut screen = Screen::start(ScreenState {
            screen: "apply".into(),
            phase: "preparing".into(),
            ..ScreenState::default()
        })
        .await
        .unwrap();
        // Press Update when the plan waits (a filesystem note, or low space).
        let base = screen.url.split("/?").next().unwrap().to_string();
        let token = screen.url.split("t=").nth(1).unwrap().to_string();
        let presser = tokio::spawn(async move {
            let c = reqwest::Client::new();
            loop {
                let s: serde_json::Value = c
                    .get(format!("{base}/api/state"))
                    .header("x-prepstick-token", &token)
                    .send()
                    .await
                    .unwrap()
                    .json()
                    .await
                    .unwrap();
                match s["phase"].as_str() {
                    Some("done") => return s,
                    Some("ready") => {
                        c.post(format!("{base}/api/action"))
                            .header("x-prepstick-token", &token)
                            .header("origin", base.as_str())
                            .json(&serde_json::json!({"action": "update", "choices": {"agree_in_place": true}}))
                            .send()
                            .await
                            .unwrap();
                    }
                    Some("failed") => panic!("{s}"),
                    _ => {}
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        });
        let applied = crate::apply_mode::apply_with_screen(
            &mut screen,
            &file,
            &root,
            true,
            std::sync::Arc::new(test_keys::keys(&[1], &[1])),
        )
        .await
        .unwrap();
        let header = UpdateFile::open(&file).unwrap().header;
        assert_eq!(applied, Some(header.body_sha256));
        let done = tokio::time::timeout(Duration::from_secs(30), presser)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(done["phase"], "done");
        assert_eq!(
            std::fs::read(root.join("maps/region-nc.pmtiles")).unwrap(),
            b"nc tiles"
        );
        // The add-on joins the stick's release.json; VERSION stays.
        assert_eq!(stick_info(&StickPaths::new(&root)).version, "1.1.0");
        assert!(prepstick_apply::stick_addons_out_of_date(&root).is_empty());
        let r = Release::parse(&std::fs::read(root.join("release.json")).unwrap()).unwrap();
        assert!(r.component("map-nc").is_some());
    }

    #[test]
    fn seen_files_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        assert!(seen(dir.path()).is_empty());
        mark_seen(dir.path(), "abc");
        mark_seen(dir.path(), "abc");
        assert_eq!(seen(dir.path()).len(), 1);
    }

    #[test]
    fn journal_page_is_self_contained() {
        let html = journal_page();
        assert!(html.contains(MSG_JOURNAL));
        assert!(html.contains("Update // Not finished"));
        // Loads nothing: no links, scripts, or remote fonts.
        for bad in ["<script", "<link", "http://", "https://", "@import", "url("] {
            assert!(!html.contains(bad), "{bad}");
        }
        // Writing rules: no em or en dashes.
        assert!(!html.contains('\u{2014}') && !html.contains('\u{2013}'));
        let dir = tempfile::tempdir().unwrap();
        let p = write_journal_page(dir.path()).unwrap();
        assert_eq!(std::fs::read_to_string(p).unwrap(), html);
    }

    #[test]
    fn stick_info_falls_back_to_this_binary() {
        let dir = tempfile::tempdir().unwrap();
        let paths = StickPaths::new(dir.path());
        let i = stick_info(&paths);
        assert_eq!(i.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(i.built.as_deref(), Some(env!("PREPSTICK_BUILD_DATE")));
        assert_eq!(i.source, "binary");
        std::fs::write(paths.version_file(), "1.0.0\n2026-11-15\n").unwrap();
        let i = stick_info(&paths);
        assert_eq!(
            (i.version.as_str(), i.built.as_deref()),
            ("1.0.0", Some("2026-11-15"))
        );
    }

    #[test]
    fn scan_lists_files_this_build_cannot_read() {
        let dir = tempfile::tempdir().unwrap();
        let paths = StickPaths::new(dir.path());
        std::fs::write(dir.path().join("x.prepstick-update"), b"not an update").unwrap();
        let s = scan(&paths, &stick_info(&paths), None);
        let r = rows(&s);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].file, "x.prepstick-update");
        assert_eq!(r[0].location, "stick");
        assert_eq!(r[0].action, "damaged");
        assert!(
            r[0].message
                .as_deref()
                .unwrap()
                .contains("Download it again")
        );
        assert!(s.full.is_none());
    }
}
