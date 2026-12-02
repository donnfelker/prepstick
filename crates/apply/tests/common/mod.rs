//! Test helpers: fixture sticks and update files built with the TEST ONLY keys.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use prepstick_apply::{Choices, Hooks, Outcome, Prepared, Volume, prepare};
use prepstick_common::release::{Component, Release, ReleaseFile, parse_sums, write_sums};
use prepstick_update::builder::{BuildOptions, LauncherSource, build_update};
use prepstick_update::{Keys, Kind, test_keys};
use sha2::{Digest, Sha256};

pub fn sha(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

/// The keys a test launcher holds: trusts signing key 1, holds launcher key 1.
pub fn keys() -> Keys {
    test_keys::keys(&[1], &[1])
}

/// One file of a release: path, contents, component, required.
#[derive(Clone)]
pub struct F {
    pub path: &'static str,
    pub data: Vec<u8>,
    pub comp: &'static str,
    pub required: bool,
}

pub fn f(path: &'static str, data: impl Into<Vec<u8>>, comp: &'static str) -> F {
    F {
        path,
        data: data.into(),
        comp,
        required: true,
    }
}

pub fn opt(path: &'static str, data: impl Into<Vec<u8>>, comp: &'static str) -> F {
    F {
        required: false,
        ..f(path, data, comp)
    }
}

pub fn release_for(version: &str, kind: &str, files: &[F], remove: &[&str]) -> Release {
    let mut comps: Vec<Component> = Vec::new();
    for x in files {
        let entry = ReleaseFile {
            path: x.path.into(),
            sha256: sha(&x.data),
            bytes: x.data.len() as u64,
        };
        match comps.iter_mut().find(|c| c.id == x.comp) {
            Some(c) => c.files.push(entry),
            None => comps.push(Component {
                id: x.comp.into(),
                required: x.required,
                title: None,
                version: None,
                files: vec![entry],
            }),
        }
    }
    Release {
        schema: 1,
        kind: kind.into(),
        version: version.into(),
        built: "2026-12-01".into(),
        min_stick_bytes: 1000,
        components: comps,
        remove: remove.iter().map(|s| s.to_string()).collect(),
        model_replacements: [("qwen-old".to_string(), "qwen-new".to_string())].into(),
        addons: vec![],
        filesystem_features: vec![],
        extra: Default::default(),
    }
}

pub type EditRelease<'a> = Box<dyn Fn(&mut Release) + 'a>;
pub type EditOptions<'a> = Box<dyn Fn(&mut BuildOptions) + 'a>;

pub struct Spec<'a> {
    pub version: &'a str,
    pub kind: Kind,
    pub files: Vec<F>,
    pub remove: Vec<&'a str>,
    /// Edit the release before it is packed.
    pub edit: Option<EditRelease<'a>>,
    /// Raw release.json instead of the generated one.
    pub raw_release: Option<String>,
    pub tweak: Option<EditOptions<'a>>,
}

impl<'a> Spec<'a> {
    pub fn full(version: &'a str, files: Vec<F>) -> Self {
        Self {
            version,
            kind: Kind::Full,
            files,
            remove: vec![],
            edit: None,
            raw_release: None,
            tweak: None,
        }
    }
}

/// Build an update file under `dir` and return its path.
pub fn build(dir: &Path, spec: &Spec) -> PathBuf {
    let src = dir.join(format!("src-{}-{}", spec.version, rand_suffix()));
    fs::create_dir_all(&src).unwrap();
    for x in &spec.files {
        let p = src.join(x.path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, &x.data).unwrap();
    }
    let kind = if spec.kind == Kind::Addon {
        "addon"
    } else {
        "full"
    };
    let mut r = release_for(spec.version, kind, &spec.files, &spec.remove);
    if let Some(e) = &spec.edit {
        e(&mut r);
    }
    let json = spec.raw_release.clone().unwrap_or_else(|| r.to_json());
    fs::write(src.join("release.json"), json).unwrap();
    let launcher = dir.join(format!("launcher-{}", rand_suffix()));
    fs::write(&launcher, b"#!/bin/sh\necho new launcher\n").unwrap();
    let mut o = BuildOptions::new(spec.version);
    o.kind = spec.kind;
    o.components = r.components.iter().map(|c| c.id.clone()).collect();
    o.chunk_size = 4096;
    o.min_stick_bytes = 1000;
    o.launchers = vec![LauncherSource {
        platform: prepstick_update::this_platform(),
        name: "prepstick".into(),
        source: launcher,
    }];
    o.signing = vec![(test_keys::signing_id(1), test_keys::signing(1))];
    o.recipients = vec![(test_keys::launcher_id(1), test_keys::launcher(1))];
    if let Some(t) = &spec.tweak {
        t(&mut o);
    }
    let out = dir.join(format!(
        "PrepStick-{}-{}.prepstick-update",
        spec.version,
        rand_suffix()
    ));
    build_update(&src, &o, &out).unwrap();
    fs::remove_dir_all(&src).unwrap();
    out
}

fn rand_suffix() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    N.fetch_add(1, Ordering::Relaxed).to_string()
}

/// Write a stick at `root` as `make-stick.sh` and an earlier update would leave it:
/// files, `VERSION`, `release.json`, `SHA256SUMS`, and some user data.
pub fn make_stick(root: &Path, version: &str, files: &[F]) {
    fs::create_dir_all(root).unwrap();
    for x in files {
        let p = root.join(x.path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, &x.data).unwrap();
    }
    fs::write(root.join("VERSION"), format!("{version}\n2026-11-15\n")).unwrap();
    let r = release_for(version, "full", files, &[]);
    fs::write(root.join("release.json"), r.to_json()).unwrap();
    fs::create_dir_all(root.join("data/images/c1")).unwrap();
    fs::write(root.join("data/app.sqlite"), b"my chats").unwrap();
    fs::write(
        root.join("data/settings.json"),
        br#"{"model_id": "qwen-old", "theme": "dark"}"#,
    )
    .unwrap();
    fs::write(root.join("data/images/c1/photo.jpg"), vec![9u8; 2000]).unwrap();
    write_stick_sums(root);
}

/// `SHA256SUMS` for every file but `data/` and itself, as `scripts/stick-sums.sh` does.
pub fn write_stick_sums(root: &Path) {
    let mut sums = BTreeMap::new();
    for (p, data) in tree(root) {
        if p.starts_with("data/") || p == "SHA256SUMS" {
            continue;
        }
        sums.insert(p, sha(&data));
    }
    fs::write(root.join("SHA256SUMS"), write_sums(&sums)).unwrap();
}

/// Every file under `dir`, relative path to contents, sorted.
pub fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            // macOS metadata files on exFAT, as scripts/stick-sums.sh skips them.
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with("._") || name == ".DS_Store" || name == ".fseventsd" {
                continue;
            }
            if e.file_type().unwrap().is_dir() {
                stack.push(e.path());
            } else {
                let rel = e
                    .path()
                    .strip_prefix(dir)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, fs::read(e.path()).unwrap());
            }
        }
    }
    out
}

/// Files outside `data/` and `backups/`.
pub fn stick_files(root: &Path) -> BTreeMap<String, Vec<u8>> {
    tree(root)
        .into_iter()
        .filter(|(p, _)| !p.starts_with("data/") && !p.starts_with("backups/"))
        .collect()
}

/// Check `SHA256SUMS` lists every file but `data/`, `backups/` and itself, correctly.
pub fn assert_sums_ok(root: &Path) {
    let sums = parse_sums(&fs::read_to_string(root.join("SHA256SUMS")).unwrap());
    let files = stick_files(root);
    for (p, data) in &files {
        if p == "SHA256SUMS" {
            continue;
        }
        assert_eq!(sums.get(p), Some(&sha(data)), "SHA256SUMS line for {p}");
    }
    for p in sums.keys() {
        assert!(files.contains_key(p), "SHA256SUMS lists missing {p}");
    }
}

static QUIET: fn(prepstick_apply::Progress) = |_| {};

pub fn quiet() -> &'static prepstick_apply::ProgressFn {
    &QUIET
}

pub fn prep(file: &Path, root: &Path) -> Prepared {
    prepare(file, root, &keys(), quiet()).unwrap()
}

/// Prepare, plan and run with `choices`.
pub fn apply(
    file: &Path,
    root: &Path,
    vol: &dyn Volume,
    choices: &Choices,
    hooks: &Hooks,
) -> Result<Outcome, prepstick_apply::ApplyError> {
    let p = prepare(file, root, &keys(), quiet())?;
    let plan = p.plan(choices, vol)?;
    p.run(&plan, choices, vol, hooks, quiet())
}

/// A volume so large that every update fits.
pub fn big(root: &Path) -> prepstick_apply::FakeVolume {
    prepstick_apply::FakeVolume::new(root, 64_000_000_000)
}
