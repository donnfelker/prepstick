//! Update files at start (phase U1 of `docs/plans/2026-11-15-stick-updater.md`).
//!
//! - The stick's version: `VERSION` at the stick root, else this binary's own.
//! - The journal check: an unfinished update blocks the normal start.
//! - The scan: update files on the stick and in Downloads are found and checked (headers
//!   only), logged, and listed in `/api/status`. Nothing is applied yet: the hand-off
//!   (`prepstick_update::hand_off`) runs only once `--apply` exists (U2).

use std::path::{Path, PathBuf};
use std::time::Duration;

use prepstick_common::{StickInfo, StickPaths, UpdateFound};
use prepstick_update::{Action, Keys, Scan, Version, find_updates};

pub const MSG_APPLY_NOT_BUILT: &str = "Applying updates is not built yet (U2).";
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

/// True when `.update/journal.json` says an update was being committed.
pub fn journal_present(paths: &StickPaths) -> bool {
    paths.update_journal().exists()
}

/// The page shown when an update did not finish (Field Kit, self-contained: it opens from
/// a file, so it carries its own styles and loads nothing).
pub fn journal_page() -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>Prep Stick: update not finished</title>
<style>
  :root {{ --ground:#141512; --panel:#1c1d19; --line:#33342d; --text:#ecebe2; --muted:#a3a396; --danger:#ff6b5b; }}
  @media (prefers-color-scheme: light) {{
    :root {{ --ground:#dcdcc6; --panel:#e9e9d8; --line:#b9b9a2; --text:#1b1c18; --muted:#4d4e44; --danger:#b3261e; }}
  }}
  body {{ margin:0; background:var(--ground); color:var(--text); font:17px/1.6 Barlow, "Segoe UI", system-ui, sans-serif; }}
  main {{ max-width:640px; margin:12vh auto; padding:0 16px; }}
  .panel {{ position:relative; background:var(--panel); border:1px solid var(--line); border-radius:2px; padding:28px 28px 20px; }}
  .c {{ position:absolute; width:16px; height:16px; border-color:var(--danger); border-style:solid; }}
  .tl {{ top:-1px; left:-1px; border-width:2px 0 0 2px; }} .tr {{ top:-1px; right:-1px; border-width:2px 2px 0 0; }}
  .bl {{ bottom:-1px; left:-1px; border-width:0 0 2px 2px; }} .br {{ bottom:-1px; right:-1px; border-width:0 2px 2px 0; }}
  .label {{ font:500 12px/1.4 "JetBrains Mono", ui-monospace, Menlo, Consolas, monospace; letter-spacing:.14em; text-transform:uppercase; color:var(--danger); margin:0 0 10px; }}
  h1 {{ font:700 40px/1 "Barlow Condensed", "Arial Narrow", sans-serif; text-transform:uppercase; letter-spacing:.02em; margin:0 0 16px; }}
  p {{ margin:0 0 12px; }} .muted {{ color:var(--muted); }}
</style>
</head>
<body>
<main>
  <div class="panel" role="alert">
    <span class="c tl"></span><span class="c tr"></span><span class="c bl"></span><span class="c br"></span>
    <p class="label">Update // Not finished</p>
    <h1>Prep Stick did not start</h1>
    <p>{MSG_JOURNAL}</p>
    <p class="muted">Leave the update file in this computer's Downloads folder or on the stick, then start Prep Stick again. You can close this tab.</p>
  </div>
</main>
</body>
</html>
"#
    )
}

/// Write [`journal_page`] to a new file in `dir` and return its path.
pub fn write_journal_page(dir: &Path) -> std::io::Result<PathBuf> {
    let mut rnd = [0u8; 6];
    rand::fill(&mut rnd);
    let path = dir.join(format!(
        "prepstick-update-not-finished-{}.html",
        hex::encode(rnd)
    ));
    std::fs::write(&path, journal_page())?;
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
            "{MSG_APPLY_NOT_BUILT} Starting Prep Stick as it is."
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_detected() {
        let dir = tempfile::tempdir().unwrap();
        let paths = StickPaths::new(dir.path());
        assert!(!journal_present(&paths));
        std::fs::create_dir_all(dir.path().join(".update")).unwrap();
        std::fs::write(dir.path().join(".update/journal.json"), "{}").unwrap();
        assert!(journal_present(&paths));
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
