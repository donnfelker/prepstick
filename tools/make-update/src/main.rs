//! `make-update`: builds Prep Stick update files from a stick image (phase U3 of
//! `docs/plans/2026-11-15-stick-updater.md`).
//!
//! - `make-update build`: `release.json` from a stick image, the full file
//!   (`PrepStick-<version>.prepstick-update`) and one add-on file per optional component
//!   (`PrepStick-addon-<id>-<version>.prepstick-update`), each signed with every signing
//!   key and wrapped for every launcher key, then read back and checked.
//! - `make-update addon`: any folder of files becomes an add-on file.
//! - `make-update stick-release`: the stick's own `release.json` (`make-stick.sh`).
//! - `make-update plan`: which component each file goes in, and the sizes, without hashing.
//! - `make-update keygen` and `pubkeys`: make keys, print the launcher build's key lists.
//! - `make-update inspect`: print an update file's header (no keys needed).
//!
//! Private keys are read from files outside the repo, on Donn's computer only; never in
//! git, never in CI (`docs/update-keys-runbook.md`). `scripts/make-update.sh` wraps this.

mod image;
mod keys;
mod pack;
mod release;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use prepstick_common::release::{Component, Release, ReleaseFile, is_safe_path};
use prepstick_update::Version;
use prepstick_update::format::{EXTENSION, MAX_CHUNK_SIZE, MIN_CHUNK_SIZE};

use crate::image::{ALL_PLATFORMS, gb, read_image};
use crate::keys::{BuildKeys, KeyKind};
use crate::release::{
    History, Inputs, addon_min_stick, addon_name, addon_release, check_addon_id,
    check_addon_version, check_gate, check_manifest_files, full_name, min_stick_for, on_disk,
};

#[derive(Debug, Parser)]
#[command(name = "make-update", about = "Builds Prep Stick update files")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Build the full update file and the add-on files from a stick image.
    Build(BuildArgs),
    /// Build one add-on file from any folder of files.
    Addon(AddonArgs),
    /// Write the stick's own release.json into a stick image (make-stick.sh runs this).
    StickRelease(StickReleaseArgs),
    /// Show which component each part of a stick image goes in, with sizes (no hashing).
    Plan(PlanArgs),
    /// Make a new signing key or launcher key in a key file outside the repo.
    Keygen(KeygenArgs),
    /// Print the key lists a release launcher build embeds.
    Pubkeys(PubkeysArgs),
    /// Print the header of an update file (needs no keys).
    Inspect { file: PathBuf },
}

#[derive(Debug, Args)]
struct ImageArgs {
    /// The stick image folder (make-stick.sh --out).
    #[arg(long)]
    image: PathBuf,
    /// Make an optional component required, so it goes in the full file (repeatable).
    #[arg(long = "required", value_name = "ID")]
    required: Vec<String>,
    /// Release history: paths to remove, model replacements, add-on versions still read
    /// (packaging/update/history.json).
    #[arg(long)]
    history: Option<PathBuf>,
    /// An earlier release's release.json: its files this release no longer has are
    /// removed by the update (repeatable).
    #[arg(long = "previous", value_name = "RELEASE_JSON")]
    previous: Vec<PathBuf>,
    /// Use this instead of the computed smallest stick size.
    #[arg(long)]
    min_stick_bytes: Option<u64>,
}

#[derive(Debug, Args)]
struct KeyArgs {
    /// Signing key file (Ed25519 private keys, `id:hex` lines), outside the repo.
    #[arg(long)]
    signing_keys: PathBuf,
    /// Launcher key file (every launcher key ever shipped, `id:hex` lines), outside the
    /// repo.
    #[arg(long)]
    launcher_keys: PathBuf,
    /// Use the TEST ONLY keys (ids `test-...`). For tests; such files open only in test
    /// launchers.
    #[arg(long)]
    allow_test_keys: bool,
    /// Plain bytes per encrypted chunk.
    #[arg(long, default_value_t = pack::DEFAULT_CHUNK)]
    chunk_size: u32,
}

#[derive(Debug, Args)]
struct BuildArgs {
    #[command(flatten)]
    image: ImageArgs,
    #[command(flatten)]
    keys: KeyArgs,
    /// Output folder (new or empty).
    #[arg(long)]
    out: PathBuf,
    /// Release version; must equal line 1 of the image's VERSION (the default).
    #[arg(long)]
    version: Option<String>,
    /// Release date in the header (YYYY-MM-DD); default: the image's build date.
    #[arg(long)]
    released: Option<String>,
    /// Build only these add-ons (repeatable). Default: every optional component.
    #[arg(long = "addon", value_name = "ID")]
    addons: Vec<String>,
    /// Build no add-on files.
    #[arg(long, conflicts_with = "addons")]
    no_addons: bool,
    /// Build no full file (add-ons only).
    #[arg(long)]
    no_full: bool,
    /// An earlier release's output folder (its downloads.json and files). An add-on whose
    /// file name it lists is not built again: the published file is checked against the
    /// keys and its listed SHA-256, and its entry goes in this release's listing
    /// (repeatable). Published files are never replaced (docs/download-page.md).
    #[arg(long = "published", value_name = "DIR")]
    published: Vec<PathBuf>,
    /// Build this add-on again although it is published (after a key rotation, when the
    /// published file fails the key check; repeatable).
    #[arg(long = "rebuild-addon", value_name = "ID")]
    rebuild_addons: Vec<String>,
    /// Build even when an add-on that earlier releases or history.json name is not in
    /// the image (repeatable). Its pack credits in library/LICENSES.md would be lost.
    #[arg(long = "allow-missing-addon", value_name = "ID")]
    allow_missing_addons: Vec<String>,
    /// Allow a full file without launchers for all four platforms (test images).
    #[arg(long)]
    allow_missing_launchers: bool,
    /// Safety gate results (default: evals/gate.json when it exists).
    #[arg(long)]
    gate: Option<PathBuf>,
    /// Pack chat models that have not passed the safety gate (pilot and test files only).
    #[arg(long)]
    allow_unvetted_models: bool,
    /// Pack vision projectors that have not passed the vision gate.
    #[arg(long)]
    allow_unvetted_vision: bool,
}

#[derive(Debug, Args)]
struct AddonArgs {
    /// Folder of files. Each file goes on the stick at `<prefix>/<path in the folder>`.
    #[arg(long)]
    dir: PathBuf,
    /// Stick folder the files go under (`maps`); default: the stick root.
    #[arg(long, default_value = "")]
    prefix: String,
    /// Component id: map-<region> (files `maps/<name>-<region>.*`), or pack-<id> or
    /// wikipedia-full (files under `library/packs/`, `library/index/<pack>.*`,
    /// `library/LICENSES-<pack>.md`). Models and the stick's required parts go through
    /// `make-update build`, which runs the safety gate.
    #[arg(long)]
    id: String,
    /// The add-on's own version (a date, a model id): part of the file name.
    #[arg(long)]
    addon_version: String,
    /// The release this add-on is built for (semver).
    #[arg(long)]
    release_version: String,
    /// Name on the Update screen.
    #[arg(long)]
    title: Option<String>,
    /// Build date (YYYY-MM-DD); default: today (UTC).
    #[arg(long)]
    built: Option<String>,
    /// Smallest stick this add-on fits, with the release on it.
    #[arg(long, required_unless_present = "full_release")]
    min_stick_bytes: Option<u64>,
    /// The release.json of the full file this add-on goes with (`make-update build`
    /// writes it): the smallest stick is that release's plus this add-on's files.
    #[arg(long, value_name = "RELEASE_JSON", conflicts_with = "min_stick_bytes")]
    full_release: Option<PathBuf>,
    #[command(flatten)]
    keys: KeyArgs,
    /// Output folder (created if missing).
    #[arg(long)]
    out: PathBuf,
}

#[derive(Debug, Args)]
struct StickReleaseArgs {
    #[command(flatten)]
    image: ImageArgs,
    /// Write here instead of `<image>/release.json`.
    #[arg(long)]
    out: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct PlanArgs {
    #[command(flatten)]
    image: ImageArgs,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = false)]
struct KeyKindArgs {
    /// Make a signing key with this id (`sign-2026a`).
    #[arg(long, value_name = "ID")]
    signing: Option<String>,
    /// Make a launcher key with this id (`launch-2026a`).
    #[arg(long, value_name = "ID")]
    launcher: Option<String>,
}

#[derive(Debug, Args)]
struct KeygenArgs {
    #[command(flatten)]
    kind: KeyKindArgs,
    /// Key file to make (or add to, with --append). Keep it outside the repo.
    #[arg(long)]
    file: PathBuf,
    /// Add the key to an existing file (rotation).
    #[arg(long)]
    append: bool,
}

#[derive(Debug, Args)]
struct PubkeysArgs {
    #[arg(long)]
    signing_keys: PathBuf,
    /// Also print PREPSTICK_LAUNCHER_KEYS: the newest launcher key (the file's last
    /// line). It is secret.
    #[arg(long)]
    launcher_keys: Option<PathBuf>,
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Build(a) => build(&a).map(|_| ()),
        Command::Addon(a) => addon(&a).map(|_| ()),
        Command::StickRelease(a) => stick_release(&a),
        Command::Plan(a) => plan(&a),
        Command::Keygen(a) => {
            let (kind, id) = match (&a.kind.signing, &a.kind.launcher) {
                (Some(id), _) => (KeyKind::Signing, id),
                (_, Some(id)) => (KeyKind::Launcher, id),
                _ => unreachable!("clap requires one"),
            };
            let line = keys::keygen(kind, id, &a.file, a.append)?;
            eprintln!("Added {id} to {}.", a.file.display());
            match kind {
                KeyKind::Signing => {
                    eprintln!("Public key, for PREPSTICK_SIGNING_PUBKEYS of new launchers:");
                }
                KeyKind::Launcher => eprintln!(
                    "Launcher key, for PREPSTICK_LAUNCHER_KEYS of new launchers. It is \
                     secret: store it as the runbook says, never in git:"
                ),
            }
            println!("{line}");
            Ok(())
        }
        Command::Pubkeys(a) => {
            let s = keys::read_key_file(&a.signing_keys, false)?;
            println!("PREPSTICK_SIGNING_PUBKEYS={}", keys::signing_pubkeys(&s));
            if let Some(l) = &a.launcher_keys {
                let l = keys::read_key_file(l, false)?;
                let newest = l.last().context("the launcher key file is empty")?;
                eprintln!("PREPSTICK_LAUNCHER_KEYS is secret; keep it out of logs.");
                println!(
                    "PREPSTICK_LAUNCHER_KEYS={}:{}",
                    newest.id,
                    hex::encode(newest.bytes)
                );
            }
            Ok(())
        }
        Command::Inspect { file } => {
            let f = prepstick_update::UpdateFile::open(&file)?;
            println!("{}", serde_json::to_string_pretty(&f.header)?);
            Ok(())
        }
    }
}

fn load_inputs(a: &ImageArgs) -> Result<(image::Image, History, Vec<Release>)> {
    let required: BTreeSet<String> = a.required.iter().cloned().collect();
    let image = read_image(&a.image, &required)?;
    let history = match &a.history {
        Some(p) => History::load(p)?,
        None => History::default(),
    };
    let previous = a
        .previous
        .iter()
        .map(|p| {
            Release::parse(&fs::read(p).with_context(|| format!("cannot read {}", p.display()))?)
                .with_context(|| format!("{} is not a release.json", p.display()))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((image, history, previous))
}

fn plan(a: &PlanArgs) -> Result<()> {
    let (image, _, _) = load_inputs(&a.image)?;
    println!("Prep Stick {} (built {})", image.version, image.built);
    let platforms: Vec<&str> = image
        .launchers
        .iter()
        .map(|l| l.platform.as_str())
        .collect();
    println!("Launchers: {}", platforms.join(", "));
    let mut full = 0u64;
    for c in &image.components {
        let file = if c.required {
            full += c.bytes();
            full_name(&image.version)
        } else {
            addon_name(&c.id, c.version.as_deref().unwrap_or("?"))
        };
        println!(
            "  {:<24} {:>4} files {:>10}  -> {file}.{EXTENSION}",
            c.id,
            c.files.len(),
            gb(c.bytes()),
        );
    }
    let req_disk = on_disk(
        image
            .required()
            .flat_map(|c| c.files.iter().map(|f| f.bytes)),
    );
    println!(
        "Full file content: {}; smallest stick: {}",
        gb(full),
        gb(a.image
            .min_stick_bytes
            .unwrap_or_else(|| min_stick_for(req_disk)))
    );
    Ok(())
}

fn stick_release(a: &StickReleaseArgs) -> Result<()> {
    let (mut image, history, previous) = load_inputs(&a.image)?;
    // Run while the image is assembled, before its SHA256SUMS is written again.
    image.hash(None, false)?;
    check_manifest_files(&image)?;
    let inputs = Inputs {
        image: &image,
        version: &image.version,
        history: &history,
        previous: &previous,
        min_stick_bytes: a.image.min_stick_bytes,
    };
    let r = inputs.stick()?;
    let out = a
        .out
        .clone()
        .unwrap_or_else(|| image.root.join(prepstick_common::release::RELEASE_FILE));
    let tmp = out.with_extension("json.tmp");
    fs::write(&tmp, r.to_json())?;
    fs::rename(&tmp, &out)?;
    eprintln!(
        "release.json: {} components ({} optional) -> {}",
        r.components.len(),
        r.components.iter().filter(|c| !c.required).count(),
        out.display()
    );
    Ok(())
}

fn check_out_dir(out: &Path) -> Result<()> {
    if out.exists() && fs::read_dir(out)?.next().is_some() {
        bail!("{} is not empty; give a new --out folder", out.display());
    }
    fs::create_dir_all(out)?;
    Ok(())
}

fn check_chunk(n: u32) -> Result<()> {
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&n) {
        bail!("--chunk-size must be {MIN_CHUNK_SIZE} to {MAX_CHUNK_SIZE}");
    }
    Ok(())
}

fn check_date(d: &str, what: &str) -> Result<()> {
    if !prepstick_common::stick::is_iso_date(d) {
        bail!("{what} {d:?} is not YYYY-MM-DD");
    }
    Ok(())
}

/// Build the files; returns what was built, for tests.
fn build(a: &BuildArgs) -> Result<Vec<pack::Built>> {
    check_chunk(a.keys.chunk_size)?;
    let keys = BuildKeys::load(
        &a.keys.signing_keys,
        &a.keys.launcher_keys,
        a.keys.allow_test_keys,
    )?;
    let (mut image, history, previous) = load_inputs(&a.image)?;
    let version = a.version.clone().unwrap_or_else(|| image.version.clone());
    if version != image.version {
        bail!(
            "--version {version} but the image's VERSION says {}; build the image for this \
             version",
            image.version
        );
    }
    version
        .parse::<Version>()
        .map_err(|e| anyhow::anyhow!("version {version:?}: {e}"))?;
    let released = a.released.clone().unwrap_or_else(|| image.built.clone());
    check_date(&released, "--released")?;

    if !a.no_full {
        let have: BTreeSet<&str> = image
            .launchers
            .iter()
            .map(|l| l.platform.as_str())
            .collect();
        let missing: Vec<&str> = ALL_PLATFORMS
            .iter()
            .copied()
            .filter(|p| !have.contains(p))
            .collect();
        if have.is_empty() {
            bail!("the image holds no launcher, so a full file can't hand off");
        }
        if !missing.is_empty() {
            if !a.allow_missing_launchers {
                bail!(
                    "the image has no launcher for {}. A full file carries a launcher for \
                     every OS (make-stick.sh --require-all); --allow-missing-launchers is for \
                     test images",
                    missing.join(", ")
                );
            }
            eprintln!("warning: no launcher for {}", missing.join(", "));
        }
    }
    let gate = a.gate.clone().or_else(|| {
        let p = PathBuf::from("evals/gate.json");
        p.is_file().then_some(p)
    });
    for n in check_gate(
        &image,
        gate.as_deref(),
        a.allow_unvetted_models,
        a.allow_unvetted_vision,
    )? {
        eprintln!("warning: {n}");
    }

    // Add-ons to build.
    let optional: Vec<String> = image.optional().map(|c| c.id.clone()).collect();
    let addons: Vec<String> = if a.no_addons {
        Vec::new()
    } else if a.addons.is_empty() {
        optional.clone()
    } else {
        for id in &a.addons {
            if !optional.contains(id) {
                bail!(
                    "--addon {id}: not an optional component of this image (have: {})",
                    optional.join(", ")
                );
            }
        }
        a.addons.clone()
    };
    if a.no_full && addons.is_empty() {
        bail!("nothing to build (--no-full and no add-ons)");
    }
    // Every add-on owners may have must be in the image: a full update writes
    // library/LICENSES.md for the image's packs, so a missing pack loses its credits.
    let named: BTreeSet<&str> = previous
        .iter()
        .flat_map(|r| r.addons.iter().map(|x| x.component.as_str()))
        .chain(history.addons.keys().map(String::as_str))
        .collect();
    let missing: Vec<&str> = named
        .into_iter()
        .filter(|id| image.component(id).is_none())
        .filter(|id| !a.allow_missing_addons.iter().any(|x| x == id))
        .collect();
    if !missing.is_empty() {
        bail!(
            "the image does not hold add-on(s) {} that earlier releases or history.json \
             name. Build the image with them (make-stick.sh --include-pack ...), or pass \
             --allow-missing-addon ID",
            missing.join(", ")
        );
    }
    // Add-ons an earlier release published under the same name.
    let mut published: BTreeMap<String, (PathBuf, pack::Built)> = BTreeMap::new();
    for dir in &a.published {
        for (name, b) in pack::read_listing(dir)? {
            published.entry(name).or_insert((dir.join(&b.file), b));
        }
    }
    check_out_dir(&a.out)?;

    // Hash what goes in: the required components (always, for release.json) and the
    // add-ons being built.
    let mut hash_ids: BTreeSet<String> = image.required().map(|c| c.id.clone()).collect();
    hash_ids.extend(addons.iter().cloned());
    eprintln!("-- hashing the image");
    image.hash(Some(&hash_ids), true)?;
    check_manifest_files(&image)?;

    let inputs = Inputs {
        image: &image,
        version: &version,
        history: &history,
        previous: &previous,
        min_stick_bytes: a.image.min_stick_bytes,
    };
    let full = inputs.full()?;
    fs::write(a.out.join("release.json"), full.to_json())?;
    let sources: BTreeMap<String, PathBuf> = image
        .components
        .iter()
        .flat_map(|c| c.files.iter())
        .map(|f| (f.path.clone(), f.abs.clone()))
        .collect();

    let mut built = Vec::new();
    if !a.no_full {
        let out = a.out.join(format!("{}.{EXTENSION}", full_name(&version)));
        eprintln!("-- {} ({} of files)", out.display(), gb(full.total_bytes()));
        pack::build_one(&pack::Job {
            release: &full,
            sources: &sources,
            launchers: &image.launchers,
            released: &released,
            chunk_size: a.keys.chunk_size,
            keys: &keys,
            out: &out,
        })?;
        built.push(pack::describe(&out, &full, &released)?);
    }
    for id in &addons {
        let c = image.component(id).expect("listed above");
        let comp = Component {
            id: c.id.clone(),
            required: false,
            title: c.title.clone(),
            version: c.version.clone(),
            files: c
                .files
                .iter()
                .map(|f| ReleaseFile {
                    path: f.path.clone(),
                    sha256: f.sha256.clone(),
                    bytes: f.bytes,
                })
                .collect(),
        };
        let r = addon_release(
            &comp,
            &version,
            &image.built,
            addon_min_stick(full.min_stick_bytes, &comp),
        )?;
        let v = comp.version.as_deref().expect("checked");
        let name = format!("{}.{EXTENSION}", addon_name(id, v));
        if let Some((file, b)) = published
            .get(&name)
            .filter(|_| !a.rebuild_addons.contains(id))
        {
            eprintln!("-- {name}: published already, checking {}", file.display());
            reuse_published(file, b, &r, &keys)?;
            built.push(b.clone());
            continue;
        }
        let out = a.out.join(&name);
        eprintln!("-- {} ({} of files)", out.display(), gb(r.total_bytes()));
        pack::build_one(&pack::Job {
            release: &r,
            sources: &sources,
            launchers: &[],
            released: &released,
            chunk_size: a.keys.chunk_size,
            keys: &keys,
            out: &out,
        })?;
        built.push(pack::describe(&out, &r, &released)?);
    }
    pack::write_listing(&a.out, &built)?;
    for b in &built {
        eprintln!("   {}  {}", b.file, gb(b.bytes));
    }
    eprintln!(
        "Built {} file(s) in {}, each signed by {} key(s) and openable by {} launcher key(s).",
        built.len(),
        a.out.display(),
        keys.signing.len(),
        keys.launcher.len()
    );
    Ok(built)
}

/// A published add-on may go in this release's listing when it is the same add-on (kind,
/// component, version, size of its files), the file on disk is the one listed, and the
/// current keys verify and open it (keys rotated since need a new build: the runbook).
fn reuse_published(file: &Path, b: &pack::Built, r: &Release, keys: &BuildKeys) -> Result<()> {
    let c = &r.components[0];
    if b.kind != "addon"
        || b.component.as_deref() != Some(c.id.as_str())
        || b.component_version != c.version
        || b.content_bytes != r.total_bytes()
    {
        bail!(
            "{} is published with other content than this image's {}. Give the add-on a \
             new version (published files are never replaced)",
            b.file,
            c.id
        );
    }
    if !file.is_file() {
        bail!(
            "{} is listed as published but not in {}; keep each release's files folder",
            b.file,
            file.parent().unwrap_or(file).display()
        );
    }
    if pack::file_sha256(file)? != b.sha256 {
        bail!("{} does not match its published SHA-256", file.display());
    }
    pack::check_keys(file, keys).with_context(|| {
        format!(
            "{} was built with other keys. Pass --rebuild-addon {} \
             (docs/update-keys-runbook.md, rotating keys)",
            b.file, c.id
        )
    })
}

/// Where a `make-update addon` file may go: a map region's files or a library pack's.
/// Models (the safety gate), launchers, engines, the manifest and the required parts are
/// refused; they come only from `make-update build`.
fn check_addon_files(id: &str, files: &[ReleaseFile]) -> Result<()> {
    let refuse = |m: String| -> Result<()> {
        bail!(
            "{m}. `make-update addon` builds map regions and library packs only; models and the stick's own parts go through `make-update build`"
        )
    };
    if files.is_empty() {
        bail!("the folder holds no files");
    }
    let region = id.strip_prefix("map-");
    let pack = if id == "wikipedia-full" {
        Some("wikipedia-full")
    } else {
        id.strip_prefix("pack-")
    };
    if region.is_none() && pack.is_none() {
        return refuse(format!(
            "--id {id} is not map-<region>, pack-<id> or wikipedia-full"
        ));
    }
    for f in files {
        // Compared case-insensitively: exFAT and NTFS fold case.
        let low = f.path.to_lowercase();
        if low.ends_with(".gguf") || low.starts_with("models/") {
            return refuse(format!("{} is a model file", f.path));
        }
        let ok = if let Some(r) = region {
            low.strip_prefix("maps/").is_some_and(|name| {
                let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
                !name.contains('/')
                    && stem
                        .strip_suffix(&format!("-{r}"))
                        .is_some_and(|k| !k.is_empty())
            })
        } else {
            let p = pack.expect("checked");
            low.starts_with("library/packs/")
                || low
                    .strip_prefix("library/index/")
                    .and_then(|n| {
                        n.strip_suffix(".sqlite")
                            .or_else(|| n.strip_suffix(".vectors.bin"))
                    })
                    .is_some_and(|stem| stem == p)
                || low == format!("library/licenses-{p}.md")
        };
        if !ok {
            return refuse(format!(
                "{} is not a file of add-on {id} (a map region's files are \
                 maps/<name>-<region>.<ext>; a pack's are library/packs/..., \
                 library/index/<pack>.sqlite or .vectors.bin, library/LICENSES-<pack>.md)",
                f.path
            ));
        }
    }
    Ok(())
}

/// Build one add-on file from a folder.
fn addon(a: &AddonArgs) -> Result<pack::Built> {
    check_chunk(a.keys.chunk_size)?;
    check_addon_id(&a.id)?;
    check_addon_version(&a.addon_version)?;
    a.release_version
        .parse::<Version>()
        .map_err(|e| anyhow::anyhow!("--release-version {:?}: {e}", a.release_version))?;
    let keys = BuildKeys::load(
        &a.keys.signing_keys,
        &a.keys.launcher_keys,
        a.keys.allow_test_keys,
    )?;
    let built = a.built.clone().unwrap_or_else(today);
    check_date(&built, "--built")?;
    let prefix = a.prefix.trim_matches('/');
    if !prefix.is_empty() && !is_safe_path(prefix) {
        bail!("--prefix {prefix:?} is not a safe stick path");
    }
    let dir = fs::canonicalize(&a.dir).with_context(|| format!("no folder {}", a.dir.display()))?;
    let mut files = Vec::new();
    let mut sources = BTreeMap::new();
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d)? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("._") || name == ".DS_Store" {
                continue;
            }
            let t = e.file_type()?;
            if t.is_symlink() {
                bail!("{} is a symbolic link", e.path().display());
            }
            if t.is_dir() {
                stack.push(e.path());
                continue;
            }
            let rel = e
                .path()
                .strip_prefix(&dir)
                .expect("under dir")
                .to_string_lossy()
                .replace('\\', "/");
            let path = if prefix.is_empty() {
                rel
            } else {
                format!("{prefix}/{rel}")
            };
            files.push(ReleaseFile {
                path: path.clone(),
                sha256: image::sha256_file(&e.path())?,
                bytes: e.metadata()?.len(),
            });
            sources.insert(path, e.path());
        }
    }
    files.sort_by(|x, y| x.path.cmp(&y.path));
    check_addon_files(&a.id, &files)?;
    let comp = Component {
        id: a.id.clone(),
        required: false,
        title: a.title.clone(),
        version: Some(a.addon_version.clone()),
        files,
    };
    let min = match (&a.min_stick_bytes, &a.full_release) {
        (Some(m), _) => *m,
        (None, Some(p)) => {
            let full = Release::parse(
                &fs::read(p).with_context(|| format!("cannot read {}", p.display()))?,
            )
            .with_context(|| format!("{} is not a release.json", p.display()))?;
            if full.kind != "full" {
                bail!("{} is not a full release's release.json", p.display());
            }
            addon_min_stick(full.min_stick_bytes, &comp)
        }
        (None, None) => bail!("give --full-release or --min-stick-bytes"),
    };
    let r = addon_release(&comp, &a.release_version, &built, min)?;
    fs::create_dir_all(&a.out)?;
    let out = a.out.join(format!(
        "{}.{EXTENSION}",
        addon_name(&a.id, &a.addon_version)
    ));
    pack::build_one(&pack::Job {
        release: &r,
        sources: &sources,
        launchers: &[],
        released: &built,
        chunk_size: a.keys.chunk_size,
        keys: &keys,
        out: &out,
    })?;
    let b = pack::describe(&out, &r, &built)?;
    eprintln!(
        "Built {} ({}, {} files)",
        out.display(),
        gb(b.bytes),
        r.components[0].files.len()
    );
    println!("{}", serde_json::to_string_pretty(&b)?);
    Ok(b)
}

/// Today's date (UTC), `YYYY-MM-DD`, from the system clock (days since 1970).
fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    civil_from_days((secs / 86_400) as i64)
}

/// Howard Hinnant's days-to-civil algorithm.
fn civil_from_days(z: i64) -> String {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn days_to_dates() {
        assert_eq!(super::civil_from_days(0), "1970-01-01");
        assert_eq!(super::civil_from_days(20_773), "2026-11-16");
        assert_eq!(super::civil_from_days(11_016), "2000-02-29");
    }
}
