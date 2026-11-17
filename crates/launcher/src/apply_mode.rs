//! `prepstick --apply <file> --stick-root <root>`: the new launcher's side of the
//! hand-off. Shows the Update screen, applies the file with `prepstick-apply`, then
//! starts Prep Stick from this same process. With `--yes` it runs in the terminal with
//! no screen, agreeing to case 2 (for scripts and the digital edition's tools).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use prepstick_apply::error::MSG_RUNNING;
use prepstick_apply::{
    ApplyError, BackupChoice, Choices, Hooks, JournalState, Mode, OsVolume, Phase, Prepared,
    Progress, SpaceCase, Volume, prepare,
};
use prepstick_common::StickPaths;
use prepstick_update::{Keys, UpdateFile};

use crate::app::{self, StartOptions};
use crate::cli::Cli;
use crate::instance;
use crate::logging;
use crate::update_screen::{
    Action, ChoicesIn, FileInfo, Release, Screen, ScreenHandle, ScreenState,
};
use crate::updates;

pub(crate) fn progress_json(p: &Progress) -> serde_json::Value {
    let mut v = serde_json::to_value(p).expect("json");
    v["label"] = serde_json::Value::String(p.phase.label().into());
    v
}

fn kind_of(mode: Mode) -> &'static str {
    match mode {
        Mode::Update => "update",
        Mode::Repair => "repair",
        Mode::Install => "install",
        Mode::Addon => "addon",
    }
}

fn location_of(file: &Path, root: &Path) -> &'static str {
    let (f, r) = (std::fs::canonicalize(file), std::fs::canonicalize(root));
    match (f, r) {
        (Ok(f), Ok(r)) if f.parent() == Some(r.join("updates").as_path()) => "stick_updates",
        (Ok(f), Ok(r)) if f.starts_with(&r) => "stick",
        _ => "downloads",
    }
}

fn default_backup_folder() -> PathBuf {
    updates::downloads_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Prep Stick backups")
}

pub(crate) fn choices_from(c: &ChoicesIn) -> Choices {
    Choices {
        leave_out: c.leave_out.iter().cloned().collect(),
        backup: match c.backup.as_deref() {
            Some("skip") => BackupChoice::Skip,
            Some("folder") => BackupChoice::Folder(
                c.backup_folder
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(default_backup_folder),
            ),
            _ => BackupChoice::Stick,
        },
        agree_in_place: c.agree_in_place,
        margin_override: None,
    }
}

fn choices_json(c: &Choices) -> serde_json::Value {
    let (backup, folder) = match &c.backup {
        BackupChoice::Stick => ("stick", String::new()),
        BackupChoice::Skip => ("skip", String::new()),
        BackupChoice::Folder(p) => ("folder", p.display().to_string()),
    };
    serde_json::json!({
        "leave_out": c.leave_out,
        "backup": backup,
        "backup_folder": folder,
        "agree_in_place": c.agree_in_place,
    })
}

pub async fn run(cli: Cli) -> anyhow::Result<()> {
    let file = cli.apply.clone().context("--apply needs a file")?;
    let paths = StickPaths::discover(cli.stick_root.clone())?;
    let root = paths.root.clone();
    logging::init(&std::env::temp_dir().join("prepstick-logs"), &cli.log_level);
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        file = %file.display(),
        root = %root.display(),
        "applying an update file"
    );
    // Prep Stick must not run from this stick while its files are replaced.
    let data = paths.data().dir;
    let lock = if data.is_dir() {
        match instance::acquire(&data) {
            Ok(instance::Acquire::Owner(l)) => Some(l),
            Ok(instance::Acquire::Running { .. }) => anyhow::bail!(MSG_RUNNING),
            Err(e) => {
                tracing::warn!("no single-instance lock ({e}); going on without it");
                None
            }
        }
    } else {
        None
    };
    if cli.yes {
        return headless(&file, &root);
    }
    let screen = Screen::start(ScreenState {
        screen: "apply".into(),
        phase: "preparing".into(),
        file: Some(FileInfo {
            name: file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            location: location_of(&file, &root).into(),
            bytes: std::fs::metadata(&file).map_or(0, |m| m.len()),
            kind: "update".into(),
        }),
        theme: crate::update_screen::theme_from(&paths.data().settings()),
        ..ScreenState::default()
    })
    .await
    .context("starting the Update screen")?;
    match std::env::var_os(updates::ENV_URL_FILE) {
        Some(f) => {
            if let Err(e) = std::fs::write(&f, &screen.url) {
                tracing::warn!("could not hand the screen address back ({e}); opening it here");
                updates::show(&screen.url, cli.no_browser);
            }
        }
        None => updates::show(&screen.url, cli.no_browser),
    }
    let confirmed = std::env::var(updates::ENV_CONFIRMED).is_ok_and(|v| v == "1");
    let mut screen = screen;
    let finished = apply_with_screen(
        &mut screen,
        &file,
        &root,
        confirmed,
        Arc::new(Keys::embedded()),
    )
    .await;
    match finished {
        Ok(body_sha256) => {
            if let Some(b) = body_sha256 {
                updates::mark_seen(&data, &b);
                // The done page listed the out-of-date add-ons; don't list them again at
                // the next start.
                let v = updates::stick_info(&paths).version;
                updates::mark_seen(&data, &updates::addons_seen_key(&v));
            }
        }
        Err(e) => {
            // The stick can't start as it is; the page says why.
            tracing::error!("{e:#}");
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            return Err(e);
        }
    }
    drop(lock);
    let handle = screen.handle();
    let mut app_cli = cli.clone();
    app_cli.apply = None;
    app_cli.stick_root = Some(root);
    let result = app::run_with(
        app_cli,
        StartOptions {
            on_url: Some(Box::new(move |url| {
                handle.update(|s| {
                    s.phase = "starting".into();
                    s.next_url = Some(url);
                })
            })),
            skip_update_offer: true,
        },
    )
    .await;
    drop(screen);
    result
}

/// Run the screen until the update is done (`Ok(Some(body hash))`), or the user starts
/// Prep Stick as it is (`Ok(None)`). `Err` when the stick can't start.
pub(crate) async fn apply_with_screen(
    screen: &mut Screen,
    file: &Path,
    root: &Path,
    confirmed: bool,
    keys: Arc<Keys>,
) -> anyhow::Result<Option<String>> {
    let handle = screen.handle();
    let progress: Arc<prepstick_apply::ProgressFn> = {
        let h = handle.clone();
        Arc::new(move |p: Progress| h.update(|s| s.progress = Some(progress_json(&p))))
    };

    // Shown with the next plan: why the last run stopped.
    let mut pending: Option<String> = None;
    // Update was pressed at least once: never start a run again without the user.
    let mut tried = false;
    loop {
        // An earlier commit that stopped: finish it first.
        if let JournalState::Resumable(j) = prepstick_apply::journal::state(root) {
            handle.update(|s| s.phase = "running".into());
            let (r, p) = (root.to_path_buf(), progress.clone());
            let done = tokio::task::spawn_blocking(move || {
                prepstick_apply::resume(&r, &Hooks::default(), &*p)
            })
            .await?;
            if let Err(e) = done {
                tracing::warn!("finishing the earlier update stopped: {e}");
                fail(&handle, &e, false);
                match next_action(screen).await {
                    Some(Action::Update { .. }) => {
                        tried = true;
                        continue;
                    }
                    _ => anyhow::bail!("{}", e.user_message()),
                }
            }
            let same = UpdateFile::open(file).is_ok_and(|f| f.header.body_sha256 == j.body_sha256);
            if same {
                handle.update(|s| {
                    s.phase = "done".into();
                    s.message = None;
                    s.update = Some(Release {
                        version: j.to.clone(),
                        date: None,
                    });
                });
                return Ok(Some(j.body_sha256));
            }
        }

        // Prepare: verify, read release.json, check the stick. Done again after every
        // stopped run, so the plan sees the stick and the journal as they are now.
        handle.update(|s| {
            s.phase = "preparing".into();
            s.message = pending.take();
        });
        let (f, r, p, k) = (
            file.to_path_buf(),
            root.to_path_buf(),
            progress.clone(),
            keys.clone(),
        );
        let prepared =
            tokio::task::spawn_blocking(move || prepare(&f, &r, &k, &*p).map(Arc::new)).await?;
        let journal_left = !matches!(prepstick_apply::journal::state(root), JournalState::None);
        let prepared = match prepared {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!("update file refused: {e}");
                fail(&handle, &e, !journal_left);
                match next_action(screen).await {
                    Some(Action::NotNow) if !journal_left => return Ok(None),
                    Some(Action::Update { .. }) => continue,
                    _ => anyhow::bail!("{}", e.user_message()),
                }
            }
        };
        handle.update(|s| {
            s.stick = prepared.stick.version.as_ref().map(|v| Release {
                version: v.clone(),
                date: prepared.stick.built.clone(),
            });
            s.update = Some(Release {
                version: prepared.release.version.clone(),
                date: Some(prepared.release.built.clone()),
            });
            if let Some(fi) = &mut s.file {
                fi.kind = kind_of(prepared.mode).into();
            }
        });
        let can_start = !journal_left;
        let resuming = prepared.journal.is_some();
        let mut choices = Choices {
            agree_in_place: resuming,
            ..Choices::default()
        };
        if let Some(j) = &prepared.journal {
            choices.leave_out = j.leave_out.iter().cloned().collect();
        }
        let mut auto = (confirmed || resuming) && !tried;
        loop {
            let plan = show_plan(&handle, &prepared, &choices, can_start)?;
            let fits = matches!(plan.case, SpaceCase::Enough)
                && plan.fs_blocked_required.is_empty()
                && plan.fs_note.is_none()
                && !plan.optional.iter().any(|o| o.fs_blocked && !o.left_out);
            let action = if auto && (fits || (resuming && plan.case == SpaceCase::AfterDeleting)) {
                auto = false;
                Some(Action::Update {
                    choices: ChoicesIn::default(),
                })
            } else {
                auto = false;
                next_action(screen).await
            };
            match action {
                None => anyhow::bail!("the Update screen closed"),
                Some(Action::NotNow) if can_start => return Ok(None),
                // Not now while the stick cannot start, and the Install screen's actions.
                Some(
                    Action::NotNow
                    | Action::Pick { .. }
                    | Action::Refresh
                    | Action::Back
                    | Action::Quit,
                ) => {}
                Some(Action::OpenStick) => {
                    if let Err(e) = open::that_detached(root) {
                        tracing::warn!("could not open the stick: {e}");
                    }
                }
                Some(Action::DeleteBackup { name }) => {
                    if let Err(e) = prepstick_apply::backup::delete(&root.join("backups"), &name) {
                        tracing::warn!("could not delete backup {name}: {e}");
                    }
                }
                Some(Action::Plan { choices: c }) => {
                    choices = choices_from(&c);
                    choices.agree_in_place |= resuming;
                }
                Some(Action::Update { choices: c }) => {
                    if c != ChoicesIn::default() {
                        choices = choices_from(&c);
                        choices.agree_in_place |= resuming;
                    }
                    handle.update(|s| {
                        s.phase = "running".into();
                        s.message = None;
                    });
                    let (pr, ch, p) = (prepared.clone(), choices.clone(), progress.clone());
                    let result = tokio::task::spawn_blocking(move || {
                        let plan = pr.plan(&ch, &OsVolume)?;
                        pr.run(&plan, &ch, &OsVolume, &Hooks::default(), &*p)
                    })
                    .await?;
                    match result {
                        Ok(outcome) => {
                            tracing::info!(version = outcome.version, "update applied");
                            handle.update(|s| {
                                s.phase = "done".into();
                                s.outcome = serde_json::to_value(&outcome).ok();
                            });
                            return Ok(Some(prepared.header.body_sha256.clone()));
                        }
                        Err(e) if e.can_retry() => {
                            tracing::warn!("update stopped: {e}");
                            pending = Some(e.user_message());
                            tried = true;
                            // Prepare again: the run may have changed the stick (case 2
                            // deletes old files) or left a journal to finish.
                            break;
                        }
                        Err(e) => {
                            tracing::error!("update failed: {e}");
                            let whole =
                                matches!(prepstick_apply::journal::state(root), JournalState::None);
                            fail(&handle, &e, whole);
                            match next_action(screen).await {
                                Some(Action::NotNow) if whole => return Ok(None),
                                Some(Action::Update { .. }) => {
                                    tried = true;
                                    break;
                                }
                                _ => anyhow::bail!("{}", e.user_message()),
                            }
                        }
                    }
                }
            }
        }
    }
}

fn show_plan(
    handle: &ScreenHandle,
    prepared: &Prepared,
    choices: &Choices,
    can_start: bool,
) -> anyhow::Result<prepstick_apply::Plan> {
    show_plan_on(handle, prepared, choices, can_start, &OsVolume)
}

/// Work out the plan on `volume` and put it on the screen.
pub(crate) fn show_plan_on(
    handle: &ScreenHandle,
    prepared: &Prepared,
    choices: &Choices,
    can_start: bool,
    volume: &dyn Volume,
) -> anyhow::Result<prepstick_apply::Plan> {
    let vol = volume.info(&prepared.root)?;
    let plan = prepared.plan_with(choices, &vol);
    let room = (plan.case == SpaceCase::NotEnough).then(|| prepared.room());
    let plan_json = serde_json::json!({
        "plan": plan,
        "room": room,
        "choices": choices_json(choices),
    });
    handle.update(|s| {
        s.phase = "ready".into();
        s.free_bytes = Some(vol.free);
        s.total_bytes = Some(vol.total);
        s.plan = Some(plan_json);
        s.can_start = can_start;
        s.can_retry = false;
    });
    Ok(plan)
}

fn fail(handle: &ScreenHandle, e: &ApplyError, can_start: bool) {
    handle.update(|s| {
        s.phase = "failed".into();
        s.message = Some(e.user_message());
        s.can_retry = true;
        s.can_start = can_start;
    });
}

async fn next_action(screen: &mut Screen) -> Option<Action> {
    screen.actions.recv().await
}

/// `--yes`: apply in the terminal, agreeing to case 2.
fn headless(file: &Path, root: &Path) -> anyhow::Result<()> {
    let last = std::sync::Mutex::new(None::<Phase>);
    let progress = move |p: Progress| {
        let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
        if *l != Some(p.phase) {
            *l = Some(p.phase);
            eprintln!("prepstick: {}", p.phase.label());
        }
    };
    if let JournalState::Resumable(_) = prepstick_apply::journal::state(root) {
        eprintln!("prepstick: finishing an earlier update");
        prepstick_apply::resume(root, &Hooks::default(), &progress)
            .map_err(|e| anyhow::anyhow!(e.user_message()))?;
    }
    let p = prepare(file, root, &Keys::embedded(), &progress)
        .map_err(|e| anyhow::anyhow!(e.user_message()))?;
    let choices = Choices {
        agree_in_place: true,
        ..Choices::default()
    };
    let plan = p.plan(&choices, &OsVolume)?;
    eprintln!(
        "prepstick: {} {} to {}: {} files ({} bytes), space case {}",
        kind_of(p.mode),
        p.stick.version.as_deref().unwrap_or("empty stick"),
        p.release.version,
        plan.write_files,
        plan.write_bytes,
        plan.case.number()
    );
    if let Some(n) = &plan.fs_note {
        eprintln!("prepstick: {n}");
    }
    let out = p
        .run(&plan, &choices, &OsVolume, &Hooks::default(), &progress)
        .map_err(|e| anyhow::anyhow!(e.user_message()))?;
    println!("Prep Stick is up to date ({}).", out.version);
    Ok(())
}
