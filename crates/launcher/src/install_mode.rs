//! The digital edition, "Prep Stick Maker" (`docs/digital-edition.md`). The user downloads
//! this same launcher and a full update file. Two ways in:
//!
//! - `prepstick --install --stick-root <drive> <update file>`: install in the terminal.
//! - The launcher started outside a stick (no `models/manifest.json` above it) with a
//!   full update file beside it: the Install screen lists the removable drives, checks
//!   the one picked, installs, and says how to start Prep Stick from it.
//!
//! Both install through `prepstick_apply::install`, the apply engine's path for an empty
//! drive. Nothing here checks a license: anyone with the two files can make a stick
//! (`docs/decisions/2026-11-16-digital-edition-install.md`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use prepstick_apply::install::{self, check_release, check_target};
use prepstick_apply::{
    Choices, Hooks, Mode, OsVolume, Phase, Progress, Refusal, SpaceCase, Volume, VolumeInfo,
    prepare,
};
use prepstick_common::StickPaths;
use prepstick_update::format::Header;
use prepstick_update::version::Version;
use prepstick_update::{Keys, Kind, UpdateFile};
use serde::Serialize;

use crate::apply_mode::{choices_from, progress_json, show_plan_on};
use crate::cli::Cli;
use crate::logging;
use crate::update_screen::{Action, FileInfo, Release, Screen, ScreenHandle, ScreenState};
use crate::updates;

/// The Install screen exits when nobody has done anything for this long.
const IDLE: Duration = Duration::from_secs(30 * 60);
/// Listing drives asks the OS about every mount; a stale network share can stall it.
const LIST_TIMEOUT: Duration = Duration::from_secs(5);

/// Folders to look in for an update file beside the launcher at `exe`: its own folder,
/// and for a macOS app bundle, the folder holding the bundle.
pub fn beside_dirs(exe: &Path) -> Vec<PathBuf> {
    let Some(dir) = exe.parent() else {
        return Vec::new();
    };
    let mut out = vec![dir.to_path_buf()];
    // <folder>/<name>.app/Contents/MacOS/<exe>
    let mut up = dir.ancestors();
    let (macos, contents, app) = (up.next(), up.next(), up.next());
    let is = |p: Option<&Path>, name: &str| p.and_then(Path::file_name).is_some_and(|n| n == name);
    if is(macos, "MacOS")
        && is(contents, "Contents")
        && app.is_some_and(|a| a.extension().is_some_and(|e| e == "app"))
        && let Some(folder) = up.next()
    {
        out.push(folder.to_path_buf());
    }
    out
}

/// The newest full update file in `dirs`, by its header's version.
pub fn newest_full(dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut best: Option<(Version, PathBuf)> = None;
    for dir in dirs {
        for p in prepstick_update::scan::list_update_files(dir) {
            let Ok(f) = UpdateFile::open(&p) else {
                continue;
            };
            if f.header.kind != Kind::Full {
                continue;
            }
            let Ok(v) = f.header.version.parse::<Version>() else {
                continue;
            };
            if best.as_ref().is_none_or(|(b, _)| v > *b) {
                best = Some((v, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// The update file to install from, when this launcher was started outside a stick
/// with no flags pointing at one and a full update file is beside it.
pub fn wanted(cli: &Cli) -> Option<PathBuf> {
    if cli.stick_root.is_some() || std::env::var_os(prepstick_common::paths::ROOT_ENV).is_some() {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    if StickPaths::find_upward(exe.parent()?).is_some() {
        return None;
    }
    newest_full(&beside_dirs(&exe))
}

/// macOS runs a downloaded app that is still in quarantine from a random read-only
/// copy (App Translocation), so the update file beside it can't be seen.
pub fn translocated(exe: &Path) -> bool {
    exe.to_string_lossy().contains("/AppTranslocation/")
}

/// What to do when started outside a stick from a translocated copy, with nothing beside
/// it: say how to move the files, rather than "no stick found".
pub fn wanted_moved(cli: &Cli) -> bool {
    if cli.stick_root.is_some() || std::env::var_os(prepstick_common::paths::ROOT_ENV).is_some() {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    translocated(&exe)
        && exe
            .parent()
            .is_some_and(|d| StickPaths::find_upward(d).is_none())
}

/// The message for [`wanted_moved`].
pub const MSG_MOVED: &str = "macOS opened this app from a hidden copy, so it can't see the Prep Stick file you downloaded with it. In Finder, make a new folder, drag Prep Stick Maker.app and the Prep Stick file into it, then open the app from that folder.";

/// The Install screen with only [`MSG_MOVED`] and a Close button.
pub async fn run_moved(cli: Cli) -> anyhow::Result<()> {
    logging::init(&std::env::temp_dir().join("prepstick-logs"), &cli.log_level);
    tracing::info!("started from a translocated copy");
    let mut screen = Screen::start(ScreenState {
        screen: "install".into(),
        phase: "moved".into(),
        message: Some(MSG_MOVED.into()),
        theme: "dark".into(),
        ..ScreenState::default()
    })
    .await
    .context("starting the Install screen")?;
    updates::show(&screen.url, cli.no_browser);
    if cli.no_browser {
        println!("Open the Install screen at {}", screen.url);
    }
    while !matches!(next(&mut screen).await, Action::Quit) {}
    screen.handle().update(|s| s.phase = "closed".into());
    tokio::time::sleep(Duration::from_secs(2)).await;
    Ok(())
}

/// One drive on the Install screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Drive {
    pub mount: String,
    pub name: String,
    pub fs: String,
    pub total: u64,
    pub free: u64,
    /// Prep Stick can go on it.
    pub ok: bool,
    /// Why not, in plain words.
    pub message: Option<String>,
    /// Works, with a caution (NTFS, APFS).
    pub note: Option<String>,
}

/// Check one drive for `header`.
pub fn assess(mount: &Path, name: &str, info: &VolumeInfo, header: &Header) -> Drive {
    let checked = check_target(mount, info, header);
    Drive {
        mount: mount.display().to_string(),
        name: if name.trim().is_empty() {
            mount
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| mount.display().to_string())
        } else {
            name.to_string()
        },
        fs: info.fs.label(),
        total: info.total,
        free: info.free,
        ok: checked.is_ok(),
        message: checked.as_ref().err().map(Refusal::user_message),
        note: checked.ok().flatten(),
    }
}

/// The volume this computer runs from: `/` on macOS and Linux, the system drive
/// (`C:\` as a rule) on Windows. Never offered.
fn system_root() -> PathBuf {
    if cfg!(windows) {
        let d = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        PathBuf::from(format!("{}\\", d.trim_end_matches('\\')))
    } else {
        PathBuf::from("/")
    }
}

/// A drive the Install screen lists: removable, writable, and not the system volume.
/// On Windows a USB drive's mount point is a root (`E:\`) too, so the test is the
/// system volume, not "has no parent".
fn offered(mount: &Path, removable: bool, read_only: bool, system: &Path) -> bool {
    removable && !read_only && mount != system
}

/// The removable, writable drives, each checked for `header`.
fn list_drives(header: &Header) -> Vec<Drive> {
    let disks = match sysinfo::Disks::new_with_refreshed_list() {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!("could not list drives: {e}");
            return Vec::new();
        }
    };
    let system = system_root();
    let mut out: Vec<Drive> = Vec::new();
    for d in disks.iter() {
        let mount = d.mount_point();
        if !offered(mount, d.is_removable(), d.is_read_only(), &system) {
            continue;
        }
        if out.iter().any(|x| Path::new(&x.mount) == mount) {
            continue;
        }
        let info = match OsVolume.info(mount) {
            Ok(i) => i,
            Err(e) => {
                tracing::debug!("skipping {}: {e}", mount.display());
                continue;
            }
        };
        out.push(assess(mount, &d.name().to_string_lossy(), &info, header));
    }
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out
}

async fn drives(header: &Header) -> Vec<Drive> {
    let h = header.clone();
    match tokio::time::timeout(
        LIST_TIMEOUT,
        tokio::task::spawn_blocking(move || list_drives(&h)),
    )
    .await
    {
        Ok(Ok(d)) => d,
        Ok(Err(e)) => {
            tracing::warn!("listing drives failed: {e}");
            Vec::new()
        }
        Err(_) => {
            tracing::warn!("listing drives took too long");
            Vec::new()
        }
    }
}

fn terminal_progress() -> impl Fn(Progress) + Send + Sync {
    let last = std::sync::Mutex::new(None::<Phase>);
    move |p: Progress| {
        let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
        if *l != Some(p.phase) {
            *l = Some(p.phase);
            eprintln!("prepstick: {}", p.phase.label());
        }
    }
}

/// The steps after an install, for the terminal and `docs/digital-edition.md`.
pub const NEXT_STEPS: &str = "Eject the drive. Then plug it into any computer, open it, and start Prep Stick: Start Prep Stick.exe on Windows, Prep Stick.app on a Mac, start-linux.sh on Linux.";

/// `prepstick --install --stick-root <drive> <update file>`.
pub async fn run_cli(cli: Cli) -> anyhow::Result<()> {
    let file = cli
        .install_file
        .clone()
        .context("--install needs an update file")?;
    let root = cli
        .stick_root
        .clone()
        .context("--install needs --stick-root")?;
    let root = std::path::absolute(&root).unwrap_or(root);
    logging::init(&std::env::temp_dir().join("prepstick-logs"), &cli.log_level);
    tracing::info!(file = %file.display(), root = %root.display(), "installing");
    let (f, r) = (file.clone(), root.clone());
    let out = tokio::task::spawn_blocking(move || {
        install::install(
            &f,
            &r,
            &Keys::embedded(),
            &OsVolume,
            &Choices::default(),
            &Hooks::default(),
            &terminal_progress(),
        )
    })
    .await?
    .map_err(|e| anyhow::anyhow!(e.user_message()))?;
    println!("Prep Stick {} is on {}.", out.version, root.display());
    println!("{NEXT_STEPS}");
    Ok(())
}

async fn next(screen: &mut Screen) -> Action {
    match tokio::time::timeout(IDLE, screen.actions.recv()).await {
        Ok(Some(a)) => a,
        _ => Action::Quit,
    }
}

/// The drive went away (pulled out) or can't be read.
const DRIVE_GONE: &str = "Prep Stick can't read the drive. If it was unplugged, plug it back in, go back to the drives and pick it again. The install goes on from where it stopped.";
/// The work stopped for a reason of this program's own.
const STOPPED: &str = "The install stopped. Go back to the drives and pick the drive again to go on from where it stopped.";

fn failed(handle: &ScreenHandle, message: String) {
    handle.update(|s| {
        s.phase = "failed".into();
        s.message = Some(message);
        s.can_retry = false;
    });
}

/// The Install screen, for the update file `file` beside this launcher.
pub async fn run_screen(cli: Cli, file: PathBuf) -> anyhow::Result<()> {
    logging::init(&std::env::temp_dir().join("prepstick-logs"), &cli.log_level);
    tracing::info!(file = %file.display(), "starting the Install screen");
    let header = UpdateFile::open(&file)
        .map_err(|e| anyhow::anyhow!(e.user_message()))?
        .header;
    let keys = Arc::new(Keys::embedded());
    let mut screen = Screen::start(ScreenState {
        screen: "install".into(),
        phase: if keys.is_empty() { "no_keys" } else { "drives" }.into(),
        message: keys
            .is_empty()
            .then(|| prepstick_update::error::MSG_NO_KEYS.to_string()),
        update: Some(Release {
            version: header.version.clone(),
            date: Some(header.released.clone()),
        }),
        file: Some(FileInfo {
            name: file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            location: "beside".into(),
            bytes: std::fs::metadata(&file).map_or(0, |m| m.len()),
            kind: "install".into(),
        }),
        total_bytes: Some(header.min_stick_bytes),
        theme: "dark".into(),
        ..ScreenState::default()
    })
    .await
    .context("starting the Install screen")?;
    updates::show(&screen.url, cli.no_browser);
    if cli.no_browser {
        println!("Open the Install screen at {}", screen.url);
    }
    let handle = screen.handle();
    if keys.is_empty() {
        while !matches!(next(&mut screen).await, Action::Quit) {}
        return Ok(());
    }
    let mut list = drives(&header).await;
    handle.update(|s| s.drives = to_json(&list));
    loop {
        match next(&mut screen).await {
            Action::Quit => break,
            Action::Refresh | Action::Back => {
                handle.update(|s| {
                    s.phase = "drives".into();
                    s.message = None;
                    s.target = None;
                    s.plan = None;
                    s.progress = None;
                    s.total_bytes = Some(header.min_stick_bytes);
                    s.free_bytes = None;
                });
                list = drives(&header).await;
                handle.update(|s| s.drives = to_json(&list));
            }
            Action::Pick { mount } => {
                // Only a drive from the list, checked again now.
                if !list.iter().any(|d| d.mount == mount) {
                    continue;
                }
                let root = PathBuf::from(&mount);
                let vol: Arc<dyn Volume> = Arc::new(OsVolume);
                match install_onto(&mut screen, &file, &root, &header, keys.clone(), vol).await? {
                    Flow::Quit => break,
                    Flow::Drives => {
                        handle.update(|s| {
                            s.phase = "drives".into();
                            s.target = None;
                            s.plan = None;
                            s.progress = None;
                            s.total_bytes = Some(header.min_stick_bytes);
                            s.free_bytes = None;
                        });
                        list = drives(&header).await;
                        handle.update(|s| s.drives = to_json(&list));
                    }
                }
            }
            _ => {}
        }
    }
    handle.update(|s| s.phase = "closed".into());
    // Let the page draw "closed" before the listener stops.
    tokio::time::sleep(Duration::from_secs(2)).await;
    Ok(())
}

fn to_json(list: &[Drive]) -> Vec<serde_json::Value> {
    list.iter()
        .filter_map(|d| serde_json::to_value(d).ok())
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
enum Flow {
    Quit,
    Drives,
}

/// Check, plan and install onto `root`, driven by the screen.
async fn install_onto(
    screen: &mut Screen,
    file: &Path,
    root: &Path,
    header: &Header,
    keys: Arc<Keys>,
    vol: Arc<dyn Volume>,
) -> anyhow::Result<Flow> {
    let handle = screen.handle();
    let progress: Arc<prepstick_apply::ProgressFn> = {
        let h = handle.clone();
        Arc::new(move |p: Progress| h.update(|s| s.progress = Some(progress_json(&p))))
    };
    handle.update(|s| {
        s.target = Some(root.display().to_string());
        s.message = None;
        s.phase = "preparing".into();
        s.progress = None;
    });
    let refused = match vol.info(root) {
        Ok(info) => check_target(root, &info, header).err(),
        Err(e) => Some(Refusal::NotEmpty(vec![e.to_string()])),
    };
    if let Some(r) = refused {
        failed(&handle, r.user_message());
        return wait_after_failure(screen).await;
    }
    if let Err(e) = install::clear_other_install(root, header) {
        tracing::warn!("could not clear a stopped install: {e}");
        failed(&handle, DRIVE_GONE.into());
        return wait_after_failure(screen).await;
    }
    let (f, r, p, k) = (
        file.to_path_buf(),
        root.to_path_buf(),
        progress.clone(),
        keys.clone(),
    );
    let prepared = match tokio::task::spawn_blocking(move || prepare(&f, &r, &k, &*p)).await {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("checking the file stopped: {e}");
            failed(&handle, STOPPED.into());
            return wait_after_failure(screen).await;
        }
    };
    let prepared = match prepared {
        Ok(p) if p.mode != Mode::Install => {
            failed(
                &handle,
                Refusal::NotFull(format!("{:?}", p.mode)).user_message(),
            );
            return wait_after_failure(screen).await;
        }
        Ok(p) => match check_release(&p.release) {
            Ok(()) => Arc::new(p),
            Err(e) => {
                failed(&handle, e.user_message());
                return wait_after_failure(screen).await;
            }
        },
        Err(e) => {
            tracing::warn!("update file refused: {e}");
            failed(&handle, e.user_message());
            return wait_after_failure(screen).await;
        }
    };
    let mut choices = Choices::default();
    loop {
        let plan = match show_plan_on(&handle, &prepared, &choices, false, &*vol) {
            Ok(plan) => plan,
            Err(e) => {
                tracing::warn!("could not read the drive: {e:#}");
                failed(&handle, DRIVE_GONE.into());
                return wait_after_failure(screen).await;
            }
        };
        match next(screen).await {
            Action::Quit => return Ok(Flow::Quit),
            Action::Back | Action::Refresh => return Ok(Flow::Drives),
            Action::Plan { choices: c } => choices = choices_from(&c),
            Action::Update { choices: c } => {
                choices = choices_from(&c);
                if plan.case == SpaceCase::TooSmall {
                    continue;
                }
                handle.update(|s| {
                    s.phase = "running".into();
                    s.message = None;
                });
                let (pr, ch, p, v) = (
                    prepared.clone(),
                    choices.clone(),
                    progress.clone(),
                    vol.clone(),
                );
                let result = match tokio::task::spawn_blocking(move || {
                    let plan = pr.plan(&ch, &*v)?;
                    pr.run(&plan, &ch, &*v, &Hooks::default(), &*p)
                })
                .await
                {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::error!("the install stopped: {e}");
                        failed(&handle, STOPPED.into());
                        return wait_after_failure(screen).await;
                    }
                };
                match result {
                    Ok(outcome) => {
                        tracing::info!(version = outcome.version, root = %root.display(), "installed");
                        handle.update(|s| {
                            s.phase = "done".into();
                            s.outcome = serde_json::to_value(&outcome).ok();
                        });
                        return wait_after_done(screen, root).await;
                    }
                    Err(e) if e.can_retry() => {
                        tracing::warn!("install stopped: {e}");
                        handle.update(|s| s.message = Some(e.user_message()));
                    }
                    Err(e) => {
                        tracing::error!("install failed: {e}");
                        failed(
                            &handle,
                            format!(
                                "{} Start the install again to go on from where it stopped.",
                                e.user_message()
                            ),
                        );
                        return wait_after_failure(screen).await;
                    }
                }
            }
            _ => {}
        }
    }
}

async fn wait_after_failure(screen: &mut Screen) -> anyhow::Result<Flow> {
    loop {
        match next(screen).await {
            Action::Quit => return Ok(Flow::Quit),
            Action::Back | Action::Refresh => return Ok(Flow::Drives),
            _ => {}
        }
    }
}

async fn wait_after_done(screen: &mut Screen, root: &Path) -> anyhow::Result<Flow> {
    loop {
        match next(screen).await {
            Action::Quit => return Ok(Flow::Quit),
            Action::Back | Action::Refresh => return Ok(Flow::Drives),
            Action::OpenStick => {
                if let Err(e) = open::that_detached(root) {
                    tracing::warn!("could not open the drive: {e}");
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prepstick_apply::{FakeVolume, FsKind};

    #[test]
    fn looks_beside_the_program_and_beside_a_mac_bundle() {
        let d = beside_dirs(Path::new("/Users/me/Downloads/prepstick"));
        assert_eq!(d, vec![PathBuf::from("/Users/me/Downloads")]);
        let d = beside_dirs(Path::new(
            "/Users/me/Downloads/Prep Stick Maker.app/Contents/MacOS/prepstick",
        ));
        assert_eq!(
            d,
            vec![
                PathBuf::from("/Users/me/Downloads/Prep Stick Maker.app/Contents/MacOS"),
                PathBuf::from("/Users/me/Downloads"),
            ]
        );
    }

    #[test]
    fn lists_usb_drives_but_not_the_system_volume() {
        let unix = Path::new("/");
        assert!(!offered(Path::new("/"), true, false, unix));
        assert!(offered(Path::new("/Volumes/USB"), true, false, unix));
        assert!(offered(Path::new("/media/me/USB"), true, false, unix));
        assert!(!offered(Path::new("/Volumes/USB"), false, false, unix));
        assert!(!offered(Path::new("/Volumes/USB"), true, true, unix));
        if cfg!(windows) {
            let win = Path::new("C:\\");
            assert!(offered(Path::new("E:\\"), true, false, win));
            assert!(!offered(Path::new("C:\\"), true, false, win));
            assert_eq!(system_root().parent(), None);
        } else {
            assert_eq!(system_root(), PathBuf::from("/"));
        }
    }

    #[test]
    fn knows_a_translocated_mac_app() {
        assert!(translocated(Path::new(
            "/private/var/folders/x/T/AppTranslocation/ABC/d/Prep Stick Maker.app/Contents/MacOS/prepstick"
        )));
        assert!(!translocated(Path::new(
            "/Users/me/Prep Stick/Prep Stick Maker.app/Contents/MacOS/prepstick"
        )));
        assert!(!MSG_MOVED.contains('\u{2014}') && !MSG_MOVED.contains('\u{2013}'));
    }

    fn header(version: &str, kind: Kind, min: u64) -> Header {
        let mut h: Header = serde_json::from_value(serde_json::json!({
            "version": version,
            "released": "2026-12-01",
            "kind": "full",
            "components": ["app"],
            "body_bytes": 16,
            "plain_bytes": 0,
            "chunk_size": 1048576,
            "nonce_prefix": "00000000000000000000000000000000",
            "body_sha256": "0000000000000000000000000000000000000000000000000000000000000000",
            "min_stick_bytes": min,
            "entries_first": "launcher/x/prepstick",
            "launchers": [],
            "signing_key_ids": [],
            "recipients": []
        }))
        .unwrap();
        h.kind = kind;
        h
    }

    #[test]
    fn drives_say_why_they_cannot_be_used() {
        let dir = tempfile::tempdir().unwrap();
        let mount = dir.path().join("USB");
        std::fs::create_dir_all(&mount).unwrap();
        let h = header("1.2.0", Kind::Full, 64_000_000_000);
        let vol = |fs: FsKind, total: u64| {
            let mut v = FakeVolume::new(&mount, total);
            v.fs = fs;
            v.info(&mount).unwrap()
        };
        let d = assess(&mount, "", &vol(FsKind::ExFat, 64_000_000_000), &h);
        assert!(d.ok && d.message.is_none() && d.note.is_none(), "{d:?}");
        assert_eq!(d.name, "USB");
        assert_eq!(d.fs, "exFAT");
        let d = assess(&mount, "KINGSTON", &vol(FsKind::Fat32, 64_000_000_000), &h);
        assert!(!d.ok);
        assert!(d.message.unwrap().contains("FAT32"));
        let d = assess(&mount, "", &vol(FsKind::ExFat, 32_000_000_000), &h);
        assert!(!d.ok && d.message.unwrap().contains("needs at least"));
        let d = assess(&mount, "", &vol(FsKind::Ntfs, 64_000_000_000), &h);
        assert!(d.ok && d.note.unwrap().contains("NTFS"));
        std::fs::write(mount.join("photo.jpg"), b"x").unwrap();
        let d = assess(&mount, "", &vol(FsKind::ExFat, 64_000_000_000), &h);
        assert!(!d.ok && d.message.unwrap().contains("photo.jpg"));
    }

    #[test]
    fn picks_the_newest_full_file_beside_it() {
        use prepstick_update::builder::{BuildOptions, build_update};
        use prepstick_update::test_keys;
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("README.txt"), b"x").unwrap();
        let build = |v: &str, kind: Kind, name: &str| {
            let mut o = BuildOptions::new(v);
            o.kind = kind;
            o.chunk_size = 4096;
            o.signing = vec![(test_keys::signing_id(1), test_keys::signing(1))];
            o.recipients = vec![(test_keys::launcher_id(1), test_keys::launcher(1))];
            build_update(&src, &o, &dir.path().join(name)).unwrap();
        };
        assert_eq!(newest_full(&[dir.path().to_path_buf()]), None);
        build("1.1.0", Kind::Full, "PrepStick-1.1.0.prepstick-update");
        build("1.3.0", Kind::Full, "PrepStick-1.3.0.prepstick-update");
        build("1.4.0", Kind::Addon, "PrepStick-addon-x.prepstick-update");
        std::fs::write(dir.path().join("junk.prepstick-update"), b"nope").unwrap();
        assert_eq!(
            newest_full(&[dir.path().to_path_buf()]),
            Some(dir.path().join("PrepStick-1.3.0.prepstick-update"))
        );
    }

    /// A full update file with a stick's root files, built with the TEST ONLY keys.
    fn full_file(dir: &Path) -> PathBuf {
        use prepstick_common::release::{Component, Release as Rel, ReleaseFile};
        use prepstick_update::builder::{BuildOptions, build_update};
        use prepstick_update::test_keys;
        use sha2::{Digest, Sha256};
        let src = dir.join("src");
        let files: [(&str, &[u8]); 3] = [
            ("README.txt", b"Read me"),
            ("start-linux.sh", b"#!/bin/sh\n"),
            ("models/manifest.json", b"{}"),
        ];
        let mut list = Vec::new();
        for (p, data) in files {
            let to = src.join(p);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::write(&to, data).unwrap();
            list.push(ReleaseFile {
                path: p.into(),
                sha256: hex::encode(Sha256::digest(data)),
                bytes: data.len() as u64,
            });
        }
        let release = Rel {
            schema: 1,
            kind: "full".into(),
            version: "1.2.0".into(),
            built: "2026-12-01".into(),
            min_stick_bytes: 1000,
            components: vec![Component {
                id: "app".into(),
                required: true,
                title: None,
                version: None,
                files: list,
            }],
            remove: vec![],
            model_replacements: Default::default(),
            addons: vec![],
            filesystem_features: vec![],
            extra: Default::default(),
        };
        std::fs::write(src.join("release.json"), release.to_json()).unwrap();
        let mut o = BuildOptions::new("1.2.0");
        o.released = "2026-12-01".into();
        o.chunk_size = 4096;
        o.min_stick_bytes = 1000;
        o.signing = vec![(test_keys::signing_id(1), test_keys::signing(1))];
        o.recipients = vec![(test_keys::launcher_id(1), test_keys::launcher(1))];
        let out = dir.join("PrepStick-1.2.0.prepstick-update");
        build_update(&src, &o, &out).unwrap();
        out
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_install_screen_installs_onto_the_drive() {
        let dir = tempfile::tempdir().unwrap();
        let file = full_file(dir.path());
        let root = dir.path().join("DRIVE");
        std::fs::create_dir_all(&root).unwrap();
        let header = UpdateFile::open(&file).unwrap().header;
        let mut screen = Screen::start(ScreenState {
            screen: "install".into(),
            phase: "drives".into(),
            ..ScreenState::default()
        })
        .await
        .unwrap();
        let base = screen.url.split("/?").next().unwrap().to_string();
        let token = screen.url.split("t=").nth(1).unwrap().to_string();
        let driver = tokio::spawn(async move {
            let c = reqwest::Client::new();
            let state = || async {
                c.get(format!("{base}/api/state"))
                    .header("x-prepstick-token", &token)
                    .send()
                    .await
                    .unwrap()
                    .json::<serde_json::Value>()
                    .await
                    .unwrap()
            };
            let post = |body: serde_json::Value| {
                c.post(format!("{base}/api/action"))
                    .header("x-prepstick-token", &token)
                    .header("origin", &base)
                    .json(&body)
                    .send()
            };
            let mut seen = Vec::new();
            for _ in 0..400 {
                let s = state().await;
                let phase = s["phase"].as_str().unwrap_or("").to_string();
                if seen.last() != Some(&phase) {
                    seen.push(phase.clone());
                    match phase.as_str() {
                        "ready" => {
                            assert_eq!(s["plan"]["plan"]["case"], "enough", "{s}");
                            post(serde_json::json!({"action": "update"})).await.unwrap();
                        }
                        "done" => {
                            post(serde_json::json!({"action": "quit"})).await.unwrap();
                            return seen;
                        }
                        "failed" => panic!("{s}"),
                        _ => {}
                    }
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            panic!("never done: {seen:?}");
        });
        let vol: Arc<dyn Volume> = Arc::new(FakeVolume::new(&root, 64_000_000_000));
        let keys = Arc::new(prepstick_update::test_keys::keys(&[1], &[1]));
        let flow = install_onto(&mut screen, &file, &root, &header, keys, vol)
            .await
            .unwrap();
        assert_eq!(flow, Flow::Quit);
        let seen = driver.await.unwrap();
        assert!(seen.contains(&"ready".to_string()), "{seen:?}");
        assert_eq!(
            std::fs::read_to_string(root.join("VERSION")).unwrap(),
            "1.2.0\n2026-12-01\n"
        );
        assert!(root.join("README.txt").is_file() && root.join("data").is_dir());
    }

    /// A drive that answers once, then is pulled out.
    struct Pulled(FakeVolume, std::sync::atomic::AtomicUsize);
    impl Volume for Pulled {
        fn info(&self, path: &Path) -> std::io::Result<VolumeInfo> {
            if self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst) > 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "gone"));
            }
            self.0.info(path)
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_pulled_drive_shows_a_message_and_goes_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = full_file(dir.path());
        let root = dir.path().join("DRIVE");
        std::fs::create_dir_all(&root).unwrap();
        let header = UpdateFile::open(&file).unwrap().header;
        let mut screen = Screen::start(ScreenState::default()).await.unwrap();
        let handle = screen.handle();
        let base = screen.url.split("/?").next().unwrap().to_string();
        let token = screen.url.split("t=").nth(1).unwrap().to_string();
        let vol: Arc<dyn Volume> = Arc::new(Pulled(
            FakeVolume::new(&root, 64_000_000_000),
            Default::default(),
        ));
        let keys = Arc::new(prepstick_update::test_keys::keys(&[1], &[1]));
        let h = handle.clone();
        let run = install_onto(&mut screen, &file, &root, &header, keys, vol);
        let back = async move {
            for _ in 0..200 {
                let mut phase = String::new();
                h.update(|s| phase = s.phase.clone());
                if phase == "failed" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            reqwest::Client::new()
                .post(format!("{base}/api/action"))
                .header("x-prepstick-token", &token)
                .header("origin", &base)
                .json(&serde_json::json!({"action": "back"}))
                .send()
                .await
                .unwrap();
        };
        let (flow, ()) = tokio::join!(run, back);
        assert_eq!(flow.unwrap(), Flow::Drives);
        let mut msg = None;
        handle.update(|s| msg = s.message.clone());
        assert_eq!(msg.as_deref(), Some(DRIVE_GONE));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_install_screen_refuses_a_drive_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let file = full_file(dir.path());
        let root = dir.path().join("DRIVE");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("notes.txt"), b"mine").unwrap();
        let header = UpdateFile::open(&file).unwrap().header;
        let mut screen = Screen::start(ScreenState::default()).await.unwrap();
        let handle = screen.handle();
        let base = screen.url.split("/?").next().unwrap().to_string();
        let token = screen.url.split("t=").nth(1).unwrap().to_string();
        let vol: Arc<dyn Volume> = Arc::new(FakeVolume::new(&root, 64_000_000_000));
        let keys = Arc::new(prepstick_update::test_keys::keys(&[1], &[1]));
        let run = install_onto(&mut screen, &file, &root, &header, keys, vol);
        let back = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            reqwest::Client::new()
                .post(format!("{base}/api/action"))
                .header("x-prepstick-token", &token)
                .header("origin", &base)
                .json(&serde_json::json!({"action": "back"}))
                .send()
                .await
                .unwrap();
        };
        let (flow, ()) = tokio::join!(run, back);
        assert_eq!(flow.unwrap(), Flow::Drives);
        let mut msg = None;
        handle.update(|s| msg = s.message.clone());
        assert!(msg.unwrap().contains("notes.txt"));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    }
}
