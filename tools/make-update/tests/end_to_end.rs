//! End to end: `make-update` builds update files from a fixture stick image with the
//! TEST ONLY keys, and the apply engine (`prepstick-apply`, W1) applies them to fixture
//! sticks: an older stick, an empty drive, add-ons on top.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use prepstick_apply::{Choices, FakeVolume, Hooks, Mode, prepare};
use prepstick_common::release::{Release, parse_sums};
use prepstick_update::{Kind, UpdateFile, test_keys};
use sha2::{Digest, Sha256};

fn sha(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

fn write(root: &Path, rel: &str, data: impl AsRef<[u8]>) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

/// A universal (x86_64 + arm64) Mach-O header, so the image has a macOS launcher.
fn macho_universal() -> Vec<u8> {
    let mut b = 0xcafe_babe_u32.to_be_bytes().to_vec();
    b.extend_from_slice(&2u32.to_be_bytes());
    for cpu in [0x0100_0007u32, 0x0100_000c] {
        b.extend_from_slice(&cpu.to_be_bytes());
        b.extend_from_slice(&[0u8; 16]);
    }
    b.extend_from_slice(b"mac launcher v2");
    b
}

const STANDARD: &[u8] = &[1u8; 300_000];
const LARGE: &[u8] = &[2u8; 500_000];
const EMBED: &[u8] = &[3u8; 20_000];

/// A stick image as `make-stick.sh --out` leaves it, version 1.1.0.
fn make_image(root: &Path, with_windows: bool) {
    write(root, "VERSION", "1.1.0\n2026-12-01\n");
    write(root, "README.txt", "Prep Stick v2\n");
    write(
        root,
        "Prep Stick.app/Contents/MacOS/prepstick",
        macho_universal(),
    );
    write(root, "Prep Stick.app/Contents/Info.plist", "<plist/>");
    write(
        root,
        "bin/linux-x64/prepstick",
        "#!/bin/sh\necho linux launcher v2\n",
    );
    write(root, "bin/linux-x64/engine-cpu/llama-server", "engine v2");
    if with_windows {
        write(root, "Start Prep Stick.exe", "MZ windows launcher v2");
    }
    write(root, "start-linux.sh", "#!/bin/sh\n");
    write(root, "licenses/Apache-2.0.txt", "license");
    write(root, "models/Qwen-4B.gguf", STANDARD);
    write(root, "models/mmproj-4B.gguf", [4u8; 1000]);
    write(root, "models/Qwen-9B.gguf", LARGE);
    write(root, "models/bge.gguf", EMBED);
    let manifest = serde_json::json!({
        "version": 1,
        "repair_url": "https://updates.prepstick.ai",
        "models": [
            {"id": "qwen-4b", "display_name": "Qwen 4B", "file": "Qwen-4B.gguf",
             "tier": "standard", "sha256": sha(STANDARD), "size_bytes": STANDARD.len(),
             "license": "Apache-2.0", "context_length": 16384, "small_model_notice": true,
             "mmproj": {"file": "mmproj-4B.gguf", "sha256": sha(&[4u8; 1000]),
                        "size_bytes": 1000, "license": "Apache-2.0"}},
            {"id": "qwen-9b", "display_name": "Qwen 9B", "file": "Qwen-9B.gguf",
             "tier": "large", "sha256": sha(LARGE), "size_bytes": LARGE.len(),
             "license": "Apache-2.0", "context_length": 16384, "small_model_notice": false}
        ],
        "embedding": {"id": "bge", "file": "bge.gguf", "sha256": sha(EMBED),
                      "size_bytes": EMBED.len(), "license": "MIT", "context_length": 512}
    });
    write(
        root,
        "models/manifest.json",
        serde_json::to_vec_pretty(&manifest).unwrap(),
    );
    write(root, "library/LICENSES.md", "# Library licenses\n");
    write(root, "library/hazards.json", "{\"hazards\": []}");
    write(root, "library/index/essentials.sqlite", [5u8; 40_000]);
    write(root, "library/index/essentials.vectors.bin", [6u8; 4_000]);
    write(
        root,
        "library/packs/essentials-2026-11-14/pack.toml",
        "id = \"essentials\"\nname = \"Essentials\"\ndate = \"2026-11-14\"\n",
    );
    write(
        root,
        "library/packs/essentials-2026-11-14/originals/a.pdf",
        "pdf",
    );
    write(root, "library/index/wikipedia-full.sqlite", [7u8; 90_000]);
    write(
        root,
        "library/index/wikipedia-full.vectors.bin",
        [8u8; 9_000],
    );
    write(
        root,
        "library/packs/wikipedia-full-2026-11-14/pack.toml",
        "id = \"wikipedia-full\"\nname = \"Full Wikipedia\"\ndate = \"2026-11-14\"\n",
    );
    write(root, "library/LICENSES-wikipedia-full.md", "articles");
    write(root, "maps/ATTRIBUTION.md", "credits");
    write(
        root,
        "maps/region-world.json",
        r#"{"name": "World overview", "built": "2026-11-17", "overview": true}"#,
    );
    write(root, "maps/basemap-world.pmtiles", [9u8; 30_000]);
    write(
        root,
        "maps/region-nc.json",
        r#"{"name": "North Carolina", "built": "2026-11-20"}"#,
    );
    write(root, "maps/basemap-nc.pmtiles", [10u8; 25_000]);
    write(root, "maps/roads-nc.bin", [11u8; 5_000]);
    write(root, "Read Without the App/index.html", "<h1>Read</h1>");
    write(root, ".metadata_never_index", "");
    write(root, ".fseventsd/no_log", "");
    fs::create_dir_all(root.join("data")).unwrap();
    write(root, "._README.txt", "apple double");
    write_sums(root);
}

/// Every file under `dir`, relative path to contents.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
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

/// `SHA256SUMS` as `scripts/stick-sums.sh` writes it.
fn write_sums(root: &Path) {
    let mut text = String::new();
    for (p, data) in tree(root) {
        if p.starts_with("data/") || p == "SHA256SUMS" || p.contains("/._") || p.starts_with("._") {
            continue;
        }
        text.push_str(&format!("{}  ./{p}\n", sha(&data)));
    }
    fs::write(root.join("SHA256SUMS"), text).unwrap();
}

/// A key file the tool accepts: outside the repo, mode 600.
fn key_file(path: &Path, lines: &[(String, [u8; 32])]) {
    let mut t = String::from("# TEST ONLY keys\n");
    for (id, k) in lines {
        t.push_str(&format!("{id}:{}\n", hex::encode(k)));
    }
    fs::write(path, t).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

struct Fx {
    dir: tempfile::TempDir,
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let fx = Self { dir };
        make_image(&fx.image(), true);
        // Two signing keys and two launcher keys: every file is signed by both and
        // opens with either.
        key_file(
            &fx.p("signing.keys"),
            &[
                (test_keys::signing_id(1), test_keys::signing(1).to_bytes()),
                (test_keys::signing_id(2), test_keys::signing(2).to_bytes()),
            ],
        );
        key_file(
            &fx.p("launcher.keys"),
            &[
                (test_keys::launcher_id(1), test_keys::launcher(1)),
                (test_keys::launcher_id(2), test_keys::launcher(2)),
            ],
        );
        fx
    }
    fn p(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }
    fn image(&self) -> PathBuf {
        self.p("image")
    }
    fn key_args(&self) -> Vec<String> {
        vec![
            "--signing-keys".into(),
            self.p("signing.keys").display().to_string(),
            "--launcher-keys".into(),
            self.p("launcher.keys").display().to_string(),
            "--allow-test-keys".into(),
            "--chunk-size".into(),
            "4096".into(),
        ]
    }
}

fn tool(args: &[String]) -> std::process::Output {
    // Test keys are accepted in CI too (production keys are not), so these run there.
    Command::new(env!("CARGO_BIN_EXE_make-update"))
        .args(args)
        .output()
        .unwrap()
}

fn ok(args: &[String]) -> String {
    let out = tool(args);
    assert!(
        out.status.success(),
        "make-update {args:?} failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn fails(args: &[String]) -> String {
    let out = tool(args);
    assert!(!out.status.success(), "make-update {args:?} should fail");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn s(x: &str) -> String {
    x.to_string()
}

/// `make-update build` with the usual test flags, into `out`.
fn build_args(fx: &Fx, out: &Path, extra: &[&str]) -> Vec<String> {
    let mut a = vec![
        s("build"),
        s("--image"),
        fx.image().display().to_string(),
        s("--out"),
        out.display().to_string(),
        s("--allow-unvetted-models"),
        s("--allow-unvetted-vision"),
    ];
    a.extend(fx.key_args());
    a.extend(extra.iter().map(|x| x.to_string()));
    a
}

/// A 1.0.0 stick: old files, an old file the new release dropped, and user data.
fn old_stick(root: &Path) {
    write(root, "VERSION", "1.0.0\n2026-11-15\n");
    write(root, "README.txt", "Prep Stick v1\n");
    write(
        root,
        "bin/linux-x64/prepstick",
        "#!/bin/sh\necho linux launcher v1\n",
    );
    write(root, "bin/linux-x64/engine-cpu/llama-server", "engine v1");
    write(root, "bin/linux-x64/engine-cpu/old.so", "dropped in 1.1.0");
    write(root, "models/Qwen-4B.gguf", STANDARD);
    write(root, "library/index/essentials.sqlite", [1u8; 40_000]);
    write(root, "data/app.sqlite", "my chats");
    write(
        root,
        "data/settings.json",
        r#"{"model_id": "qwen-old", "theme": "dark"}"#,
    );
    write(root, "data/images/c1/photo.jpg", [9u8; 2000]);
    write_sums(root);
}

fn keys_1() -> prepstick_update::Keys {
    test_keys::keys(&[1], &[1])
}

fn quiet() -> &'static prepstick_apply::ProgressFn {
    static Q: fn(prepstick_apply::Progress) = |_| {};
    &Q
}

fn apply(file: &Path, root: &Path, keys: &prepstick_update::Keys) -> prepstick_apply::Outcome {
    let p = prepare(file, root, keys, quiet()).unwrap();
    let vol = FakeVolume::new(root, 64_000_000_000);
    let choices = Choices::default();
    let plan = p.plan(&choices, &vol).unwrap();
    p.run(&plan, &choices, &vol, &Hooks::default(), quiet())
        .unwrap()
}

/// The image's files that a full file carries (required components).
fn required_files(image: &Path) -> BTreeMap<String, Vec<u8>> {
    tree(image)
        .into_iter()
        .filter(|(p, _)| {
            !p.starts_with("data/")
                && !p.starts_with(".fseventsd/")
                && !p.starts_with("._")
                && !["VERSION", "SHA256SUMS", "release.json"].contains(&p.as_str())
                && !p.contains("wikipedia-full")
                && !p.ends_with("-nc.pmtiles")
                && !p.ends_with("-nc.bin")
                && p != "maps/region-nc.json"
                && p != "models/Qwen-9B.gguf"
        })
        .collect()
}

#[test]
fn builds_full_and_addons_and_applies_them_to_an_old_stick() {
    let fx = Fx::new();
    // An earlier release listed old.so; this one doesn't, so the update removes it.
    let previous = fx.p("release-1.0.0.json");
    let prev = serde_json::json!({
        "schema": 1, "kind": "full", "version": "1.0.0", "built": "2026-11-15",
        "min_stick_bytes": 1000,
        "components": [{"id": "app", "required": true, "files": [
            {"path": "bin/linux-x64/engine-cpu/old.so", "sha256": sha(b"dropped in 1.1.0"), "bytes": 16}
        ]}]
    });
    fs::write(&previous, prev.to_string()).unwrap();
    let history = fx.p("history.json");
    fs::write(
        &history,
        r#"{"_about": "test", "remove": ["library/index/library.sqlite"],
            "model_replacements": {"qwen-old": "qwen-4b"},
            "addons": {"wikipedia-full": {"versions": ["2026-10-01"]}}}"#,
    )
    .unwrap();
    let out = fx.p("out");
    ok(&build_args(
        &fx,
        &out,
        &[
            "--history",
            &history.display().to_string(),
            "--previous",
            &previous.display().to_string(),
        ],
    ));

    let full = out.join("PrepStick-1.1.0.prepstick-update");
    let wiki = out.join("PrepStick-addon-wikipedia-full-2026-11-14.prepstick-update");
    let large = out.join("PrepStick-addon-large-model-qwen-9b.prepstick-update");
    let nc = out.join("PrepStick-addon-map-nc-2026-11-20.prepstick-update");
    for f in [&full, &wiki, &large, &nc] {
        assert!(f.is_file(), "{} built", f.display());
    }
    assert!(
        !out.join("PrepStick-addon-map-world-2026-11-17.prepstick-update")
            .exists()
    );
    let names: Vec<String> = tree(&out).into_keys().collect();
    assert_eq!(
        names.len(),
        7,
        "four files, release.json, downloads.json, SHA256SUMS: {names:?}"
    );

    // The header: launchers for every platform, both signatures, both recipients.
    let h = UpdateFile::open(&full).unwrap().header;
    assert_eq!(h.kind, Kind::Full);
    assert_eq!(h.version, "1.1.0");
    assert_eq!(h.released, "2026-12-01");
    let platforms: Vec<&str> = h.launchers.iter().map(|l| l.platform.as_str()).collect();
    assert_eq!(
        platforms,
        [
            "macos-aarch64",
            "macos-x86_64",
            "linux-x86_64",
            "windows-x86_64"
        ]
    );
    assert_eq!(h.launchers[3].path, "launcher/windows-x86_64/prepstick.exe");
    assert_eq!(h.signing_key_ids, ["test-sign-1", "test-sign-2"]);
    assert_eq!(h.recipients.len(), 2);
    assert_eq!(
        h.components,
        [
            "app",
            "model-standard",
            "library-essentials",
            "fallback",
            "map-world"
        ]
    );
    let ha = UpdateFile::open(&wiki).unwrap().header;
    assert_eq!(ha.kind, Kind::Addon);
    assert!(ha.launchers.is_empty());
    assert_eq!(ha.entries_first, "release.json");

    // release.json: required components, add-on versions, remove, replacements.
    let r = Release::parse(&fs::read(out.join("release.json")).unwrap()).unwrap();
    assert!(r.components.iter().all(|c| c.required));
    assert_eq!(
        r.remove,
        [
            "bin/linux-x64/engine-cpu/old.so",
            "library/index/library.sqlite"
        ]
    );
    assert_eq!(r.model_replacements["qwen-old"], "qwen-4b");
    let wiki_compat = r
        .addons
        .iter()
        .find(|a| a.component == "wikipedia-full")
        .unwrap();
    assert_eq!(wiki_compat.versions, ["2026-11-14", "2026-10-01"]);
    assert_eq!(
        wiki_compat.download.as_deref(),
        Some("PrepStick-addon-wikipedia-full-2026-11-14")
    );
    assert!(r.addons.iter().any(|a| a.component == "large-model"));
    assert!(r.addons.iter().any(|a| a.component == "map-nc"));
    assert!(r.min_stick_bytes > 512 * 1024 * 1024);

    // downloads.json and SHA256SUMS list the four files.
    let d: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("downloads.json")).unwrap()).unwrap();
    assert_eq!(d["files"].as_array().unwrap().len(), 4);
    assert_eq!(d["files"][0]["file"], "PrepStick-1.1.0.prepstick-update");
    let sums = fs::read_to_string(out.join("SHA256SUMS")).unwrap();
    assert!(sums.contains(&format!(
        "{}  PrepStick-1.1.0.prepstick-update",
        sha(&fs::read(&full).unwrap())
    )));

    // Apply the full file to a 1.0.0 stick. A launcher holding only signing key 2 and
    // launcher key 2 opens it too.
    let stick = fx.p("stick");
    old_stick(&stick);
    let o = apply(&full, &stick, &test_keys::keys(&[2], &[2]));
    assert_eq!(o.mode, Mode::Update);
    let on_stick = tree(&stick);
    for (p, data) in required_files(&fx.image()) {
        assert_eq!(on_stick.get(&p), Some(&data), "{p} on the updated stick");
    }
    assert!(
        !stick.join("bin/linux-x64/engine-cpu/old.so").exists(),
        "removed"
    );
    assert!(
        !stick.join("models/Qwen-9B.gguf").exists(),
        "add-ons stay out"
    );
    assert_eq!(
        fs::read_to_string(stick.join("VERSION")).unwrap(),
        "1.1.0\n2026-12-01\n"
    );
    assert_eq!(
        fs::read(stick.join("data/app.sqlite")).unwrap(),
        b"my chats"
    );
    let settings = fs::read_to_string(stick.join("data/settings.json")).unwrap();
    assert!(settings.contains("qwen-4b"), "model replaced: {settings}");
    assert!(stick.join("backups").is_dir(), "data backed up");
    // SHA256SUMS on the stick checks out.
    let sums = parse_sums(&fs::read_to_string(stick.join("SHA256SUMS")).unwrap());
    for (p, data) in tree(&stick) {
        if p.starts_with("data/") || p.starts_with("backups/") || p == "SHA256SUMS" {
            continue;
        }
        assert_eq!(sums.get(&p), Some(&sha(&data)), "SHA256SUMS line for {p}");
    }

    // Add-ons on top: Full Wikipedia, the Large model, a map region.
    for f in [&wiki, &large, &nc] {
        let o = apply(f, &stick, &keys_1());
        assert_eq!(o.mode, Mode::Addon);
    }
    assert_eq!(
        fs::read(stick.join("models/Qwen-9B.gguf")).unwrap(),
        LARGE.to_vec()
    );
    assert!(stick.join("library/index/wikipedia-full.sqlite").is_file());
    assert!(
        stick
            .join("library/packs/wikipedia-full-2026-11-14/pack.toml")
            .is_file()
    );
    assert!(stick.join("maps/roads-nc.bin").is_file());
    let sr = Release::parse(&fs::read(stick.join("release.json")).unwrap()).unwrap();
    let wc = sr.component("wikipedia-full").unwrap();
    assert!(!wc.required);
    assert_eq!(wc.version.as_deref(), Some("2026-11-14"));
    assert!(prepstick_apply::stick_addons_out_of_date(&stick).is_empty());

    // Repair with the same full file: nothing to rewrite, the stick is unchanged.
    let before = tree(&stick);
    let o = apply(&full, &stick, &keys_1());
    assert_eq!(o.mode, Mode::Repair);
    assert_eq!(o.written, 0);
    let after = tree(&stick);
    for (p, data) in &before {
        if p.starts_with("data/") || p.starts_with("backups/") {
            continue;
        }
        assert_eq!(after.get(p), Some(data), "{p} unchanged by Repair");
    }
}

#[test]
fn installs_onto_an_empty_drive_like_the_image() {
    let fx = Fx::new();
    let out = fx.p("out");
    ok(&build_args(&fx, &out, &["--no-addons"]));
    assert_eq!(
        tree(&out).len(),
        4,
        "full file, release.json, downloads.json, SHA256SUMS"
    );
    let drive = fx.p("drive");
    fs::create_dir_all(&drive).unwrap();
    let o = apply(
        &out.join("PrepStick-1.1.0.prepstick-update"),
        &drive,
        &keys_1(),
    );
    assert_eq!(o.mode, Mode::Install);
    let got: BTreeMap<String, Vec<u8>> = tree(&drive)
        .into_iter()
        .filter(|(p, _)| !["VERSION", "SHA256SUMS", "release.json"].contains(&p.as_str()))
        .collect();
    // The full file's files, plus the empty marker make-stick.sh writes, which the
    // install writes too (no release lists the OS's .fseventsd folder).
    let mut want = required_files(&fx.image());
    want.insert(".fseventsd/no_log".into(), Vec::new());
    assert_eq!(got, want);
    assert!(drive.join("data").is_dir());
}

#[test]
fn stick_release_lists_every_component_of_the_image() {
    let fx = Fx::new();
    ok(&[
        s("stick-release"),
        s("--image"),
        fx.image().display().to_string(),
    ]);
    let r = Release::parse(&fs::read(fx.image().join("release.json")).unwrap()).unwrap();
    let ids: Vec<(&str, bool)> = r
        .components
        .iter()
        .map(|c| (c.id.as_str(), c.required))
        .collect();
    assert_eq!(
        ids,
        [
            ("app", true),
            ("model-standard", true),
            ("library-essentials", true),
            ("fallback", true),
            ("map-world", true),
            ("large-model", false),
            ("map-nc", false),
            ("wikipedia-full", false),
        ]
    );
    // Nothing the launcher writes itself, nothing from data/ or macOS metadata.
    for (_, f) in r.files() {
        assert!(!f.path.starts_with("data/") && !f.path.starts_with(".fseventsd"));
        assert!(!f.path.contains("._"), "{}", f.path);
    }
    assert!(prepstick_apply::stick_addons_out_of_date(&fx.image()).is_empty());

    // `plan` lists the same, without hashing.
    let plan = ok(&[s("plan"), s("--image"), fx.image().display().to_string()]);
    assert!(
        plan.contains("PrepStick-addon-map-nc-2026-11-20.prepstick-update"),
        "{plan}"
    );
    assert!(plan.contains("macos-aarch64, macos-x86_64, linux-x86_64, windows-x86_64"));
}

#[test]
fn a_folder_becomes_an_addon_file() {
    let fx = Fx::new();
    let out = fx.p("out");
    ok(&build_args(&fx, &out, &["--no-addons"]));
    let stick = fx.p("stick");
    old_stick(&stick);
    apply(
        &out.join("PrepStick-1.1.0.prepstick-update"),
        &stick,
        &keys_1(),
    );

    // What map-build extract-region leaves: region files in one folder.
    let region = fx.p("region-tn");
    write(&region, "basemap-tn.pmtiles", [12u8; 9_000]);
    write(&region, "gazetteer-tn.sqlite", [13u8; 3_000]);
    write(
        &region,
        "region-tn.json",
        r#"{"name": "Tennessee", "built": "2026-12-02"}"#,
    );
    let addons = fx.p("addons");
    let mut a = vec![
        s("addon"),
        s("--dir"),
        region.display().to_string(),
        s("--prefix"),
        s("maps"),
        s("--id"),
        s("map-tn"),
        s("--addon-version"),
        s("2026-12-02"),
        s("--release-version"),
        s("1.1.0"),
        s("--title"),
        s("Map: Tennessee"),
        s("--built"),
        s("2026-12-02"),
        s("--out"),
        addons.display().to_string(),
        s("--full-release"),
        out.join("release.json").display().to_string(),
    ];
    a.extend(fx.key_args());
    let printed = ok(&a);
    assert!(printed.contains("\"component\": \"map-tn\""), "{printed}");
    let file = addons.join("PrepStick-addon-map-tn-2026-12-02.prepstick-update");
    let o = apply(&file, &stick, &keys_1());
    assert_eq!(o.mode, Mode::Addon);
    assert_eq!(
        fs::read(stick.join("maps/basemap-tn.pmtiles")).unwrap(),
        vec![12u8; 9_000]
    );
    let sr = Release::parse(&fs::read(stick.join("release.json")).unwrap()).unwrap();
    assert_eq!(sr.component("map-tn").unwrap().title(), "Map: Tennessee");

    // The smallest stick is the full release's plus the add-on's files.
    let full = Release::parse(&fs::read(out.join("release.json")).unwrap()).unwrap();
    let r: serde_json::Value = serde_json::from_str(&printed).unwrap();
    assert_eq!(
        r["min_stick_bytes"].as_u64().unwrap(),
        full.min_stick_bytes + 3 * 128 * 1024
    );

    // Ids and versions that can't be file names are refused.
    let set = |args: &[String], flag: &str, v: &str| {
        let mut b = args.to_vec();
        let i = b.iter().position(|x| x == flag).unwrap();
        b[i + 1] = v.to_string();
        b
    };
    assert!(fails(&set(&a, "--id", "Map TN")).contains("add-on id"));
    // Required parts, models and files outside a region's or pack's are refused.
    for id in [
        "app",
        "model-standard",
        "library-essentials",
        "fallback",
        "large-model",
    ] {
        let e = fails(&set(&a, "--id", id));
        assert!(
            e.contains("map regions and library packs only"),
            "{id}: {e}"
        );
    }
    let e = fails(&set(&a, "--id", "map-nc"));
    assert!(e.contains("is not a file of add-on map-nc"), "{e}");
    for prefix in ["", "Data", "models", "bin/linux-x64"] {
        let e = fails(&set(&a, "--prefix", prefix));
        assert!(
            e.contains("map regions and library packs only"),
            "{prefix}: {e}"
        );
    }
    let model = fx.p("model");
    write(&model, "basemap-tn.gguf", [1u8; 10]);
    let e = fails(&set(&a, "--dir", &model.display().to_string()));
    assert!(e.contains("is a model file"), "{e}");
    let pack = fx.p("pack");
    write(&pack, "index/self-reliance.sqlite", [1u8; 10]);
    write(&pack, "packs/self-reliance/pack.json", "{}");
    write(&pack, "manifest.json", "{}");
    let mut p = set(&a, "--dir", &pack.display().to_string());
    p = set(&p, "--prefix", "library");
    p = set(&p, "--id", "pack-self-reliance");
    let e = fails(&p);
    assert!(e.contains("library/manifest.json is not a file"), "{e}");
    let mut no_min = a.clone();
    let i = no_min.iter().position(|x| x == "--full-release").unwrap();
    no_min.drain(i..i + 2);
    assert!(fails(&no_min).contains("--min-stick-bytes"));
}

#[test]
fn refuses_unsafe_builds() {
    let fx = Fx::new();

    // A model that has not passed the safety gate.
    let mut a = build_args(&fx, &fx.p("o1"), &[]);
    a.retain(|x| x != "--allow-unvetted-models");
    assert!(fails(&a).contains("safety gate"));

    // A key file other users can read.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(fx.p("signing.keys"), fs::Permissions::from_mode(0o644)).unwrap();
        assert!(fails(&build_args(&fx, &fx.p("o2"), &[])).contains("chmod 600"));
        fs::set_permissions(fx.p("signing.keys"), fs::Permissions::from_mode(0o600)).unwrap();
    }

    // Test keys without --allow-test-keys.
    let mut a = build_args(&fx, &fx.p("o3"), &[]);
    a.retain(|x| x != "--allow-test-keys");
    assert!(fails(&a).contains("test key"));

    // A version other than the image's.
    assert!(fails(&build_args(&fx, &fx.p("o4"), &["--version", "1.2.0"])).contains("VERSION"));

    // An image changed after its SHA256SUMS was written.
    write(&fx.image(), "README.txt", "edited by hand\n");
    assert!(fails(&build_args(&fx, &fx.p("o5"), &[])).contains("SHA256SUMS"));
    write_sums(&fx.image());

    // A full file without a Windows launcher.
    let img2 = fx.p("image2");
    make_image(&img2, false);
    let mut a = build_args(&fx, &fx.p("o6"), &["--no-addons"]);
    let i = a.iter().position(|x| x == "--image").unwrap();
    a[i + 1] = img2.display().to_string();
    assert!(fails(&a).contains("windows-x86_64"));
    a.push(s("--allow-missing-launchers"));
    ok(&a);

    // An output folder that already holds files.
    assert!(fails(&build_args(&fx, &fx.p("o6"), &[])).contains("not empty"));
}

#[test]
fn reuses_published_addons_and_refuses_missing_ones() {
    let fx = Fx::new();
    let first = fx.p("1.0.9");
    ok(&build_args(&fx, &first, &["--addon", "map-nc"]));
    let nc = "PrepStick-addon-map-nc-2026-11-20.prepstick-update";
    let listing = |dir: &Path| -> serde_json::Value {
        serde_json::from_slice(&fs::read(dir.join("downloads.json")).unwrap()).unwrap()
    };
    let entry = |dir: &Path| {
        listing(dir)["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["file"] == nc)
            .cloned()
            .unwrap()
    };

    // The next build lists the published add-on and does not build it again.
    let second = fx.p("1.1.0");
    let pubd = first.display().to_string();
    ok(&build_args(
        &fx,
        &second,
        &["--addon", "map-nc", "--published", &pubd],
    ));
    assert!(!second.join(nc).exists(), "not built again");
    assert_eq!(entry(&second), entry(&first));
    let sums = fs::read_to_string(second.join("SHA256SUMS")).unwrap();
    assert!(
        sums.contains(&format!(
            "{}  {nc}",
            entry(&first)["sha256"].as_str().unwrap()
        )),
        "{sums}"
    );

    // A published file that changed on disk, or is gone, is refused.
    let saved = fs::read(first.join(nc)).unwrap();
    fs::write(first.join(nc), b"not the published file").unwrap();
    let e = fails(&build_args(
        &fx,
        &fx.p("o2"),
        &["--addon", "map-nc", "--published", &pubd],
    ));
    assert!(e.contains("published SHA-256"), "{e}");
    fs::remove_file(first.join(nc)).unwrap();
    let e = fails(&build_args(
        &fx,
        &fx.p("o3"),
        &["--addon", "map-nc", "--published", &pubd],
    ));
    assert!(e.contains("keep each release's files folder"), "{e}");
    fs::write(first.join(nc), saved).unwrap();
    // --rebuild-addon builds it again (after a key rotation).
    let third = fx.p("o6");
    ok(&build_args(
        &fx,
        &third,
        &[
            "--addon",
            "map-nc",
            "--published",
            &pubd,
            "--rebuild-addon",
            "map-nc",
        ],
    ));
    assert!(third.join(nc).is_file());
    assert_ne!(entry(&third)["sha256"], entry(&first)["sha256"]);

    // An add-on that history.json names must be in the image.
    let history = fx.p("history.json");
    fs::write(
        &history,
        r#"{"addons": {"pack-self-reliance": {"versions": ["2026-11-16"]}}}"#,
    )
    .unwrap();
    let h = history.display().to_string();
    let e = fails(&build_args(
        &fx,
        &fx.p("o4"),
        &["--no-addons", "--history", &h],
    ));
    assert!(e.contains("pack-self-reliance"), "{e}");
    ok(&build_args(
        &fx,
        &fx.p("o5"),
        &[
            "--no-addons",
            "--history",
            &h,
            "--allow-missing-addon",
            "pack-self-reliance",
        ],
    ));
}

#[test]
fn inspect_prints_the_header_without_keys() {
    let fx = Fx::new();
    let out = fx.p("out");
    ok(&build_args(&fx, &out, &["--addon", "map-nc", "--no-full"]));
    assert_eq!(
        tree(&out).len(),
        4,
        "one add-on, release.json, listing, sums"
    );
    let printed = ok(&[
        s("inspect"),
        out.join("PrepStick-addon-map-nc-2026-11-20.prepstick-update")
            .display()
            .to_string(),
    ]);
    let h: serde_json::Value = serde_json::from_str(&printed).unwrap();
    assert_eq!(h["kind"], "addon");
    assert_eq!(h["components"][0], "map-nc");
}

/// What `map-build extract-region us-ri` leaves in `maps/` (W4), small: a Protomaps
/// basemap header, a gazetteer with two places, and the region file with its box.
fn fixture_region(maps: &Path) {
    let bbox = [-71.9, 41.1, -71.1, 42.1];
    let mut tiles = prepstick_maps::pmtiles::fake_header(1, 0, 15, bbox);
    tiles.extend_from_slice(&[14u8; 6_000]);
    write(maps, "basemap-us-ri.pmtiles", tiles);
    let g = prepstick_maps::GazetteerWriter::create(&maps.join("gazetteer-us-ri.sqlite")).unwrap();
    g.add("Providence", "city", 41.824, -71.413).unwrap();
    g.add("Rhode Island Hospital", "hospital", 41.810, -71.410)
        .unwrap();
    g.set_meta("built", "2026-11-18").unwrap();
    g.finish().unwrap();
    let region = serde_json::json!({
        "name": "Rhode Island",
        "built": "2026-11-18",
        "schema": "protomaps",
        "overview": false,
        "component": "map-us-ri",
        "bbox": bbox,
        "boxes": [bbox],
        "max_zoom": 15,
        "safety_pois": true,
        "attribution": ["© OpenStreetMap contributors", "GeoNames (CC BY 4.0)"],
        "credits_md": "## Region add-on: Rhode Island\n\n- Tiles: Protomaps basemap.\n",
    });
    write(
        maps,
        "region-us-ri.json",
        serde_json::to_vec_pretty(&region).unwrap(),
    );
}

/// The merged launch work together: the full file carries the fallback folder (W6),
/// a Protomaps region from map-build (W4) and the self-reliance book pack (W8) become
/// add-on files (W2), and each reaches the stick in a form the app reads.
#[test]
fn packs_the_fallback_a_fixture_region_and_the_book_pack() {
    let fx = Fx::new();
    let image = fx.image();
    write(
        &image,
        "Read Without the App/topics/water.html",
        "<h1>Water</h1>",
    );
    fixture_region(&image.join("maps"));
    write(&image, "library/index/self-reliance.sqlite", [15u8; 20_000]);
    write(
        &image,
        "library/index/self-reliance.vectors.bin",
        [16u8; 2_000],
    );
    write(
        &image,
        "library/packs/self-reliance-2026-11-16/pack.toml",
        "id = \"self-reliance\"\nname = \"Self-reliance books\"\ndate = \"2026-11-16\"\n",
    );
    // The pack's credits travel in its add-on, not in the required LICENSES.md.
    write(
        &image,
        "library/LICENSES-self-reliance.md",
        "# Library licenses: Self-reliance books\n\n| Book | public-domain |",
    );
    write_sums(&image);

    let out = fx.p("out");
    ok(&build_args(&fx, &out, &[]));
    let full = out.join("PrepStick-1.1.0.prepstick-update");
    let ri = out.join("PrepStick-addon-map-us-ri-2026-11-18.prepstick-update");
    let books = out.join("PrepStick-addon-pack-self-reliance-2026-11-16.prepstick-update");
    for f in [&full, &ri, &books] {
        assert!(f.is_file(), "{} built", f.display());
    }

    // The fallback is required and in the full file; the region and the books are not.
    let h = UpdateFile::open(&full).unwrap().header;
    assert!(h.components.iter().any(|c| c == "fallback"));
    assert!(!h.components.iter().any(|c| c == "map-us-ri"));
    assert!(!h.components.iter().any(|c| c == "pack-self-reliance"));
    let r = Release::parse(&fs::read(out.join("release.json")).unwrap()).unwrap();
    let fb = r.component("fallback").unwrap();
    assert!(fb.required);
    assert_eq!(
        fb.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
        [
            "Read Without the App/index.html",
            "Read Without the App/topics/water.html"
        ]
    );
    let ri_compat = r
        .addons
        .iter()
        .find(|a| a.component == "map-us-ri")
        .unwrap();
    assert_eq!(ri_compat.versions, ["2026-11-18"]);
    assert!(r.addons.iter().any(|a| a.component == "pack-self-reliance"));
    assert!(
        r.components
            .iter()
            .filter(|c| c.required)
            .all(|c| c.files.iter().all(|f| !f.path.contains("self-reliance"))),
        "the book pack's list is not in a required component"
    );

    // Install the full file onto an empty drive, then the two add-ons.
    let stick = fx.p("drive");
    fs::create_dir_all(&stick).unwrap();
    let o = apply(&full, &stick, &keys_1());
    assert_eq!(o.mode, Mode::Install);
    assert_eq!(
        fs::read_to_string(stick.join("Read Without the App/topics/water.html")).unwrap(),
        "<h1>Water</h1>"
    );
    assert!(!stick.join("maps/basemap-us-ri.pmtiles").exists());
    for f in [&ri, &books] {
        assert_eq!(apply(f, &stick, &keys_1()).mode, Mode::Addon);
    }
    for p in [
        "maps/basemap-us-ri.pmtiles",
        "maps/gazetteer-us-ri.sqlite",
        "maps/region-us-ri.json",
        "library/index/self-reliance.sqlite",
        "library/index/self-reliance.vectors.bin",
        "library/packs/self-reliance-2026-11-16/pack.toml",
        "library/LICENSES-self-reliance.md",
    ] {
        assert_eq!(
            fs::read(stick.join(p)).unwrap(),
            fs::read(image.join(p)).unwrap(),
            "{p} on the stick"
        );
    }
    let sr = Release::parse(&fs::read(stick.join("release.json")).unwrap()).unwrap();
    assert!(sr.component("fallback").unwrap().required);
    assert_eq!(
        sr.component("map-us-ri").unwrap().title(),
        "Map: Rhode Island"
    );
    assert!(!sr.component("pack-self-reliance").unwrap().required);

    // The app reads the region off the stick as a Protomaps add-on above the world
    // overview, with its box and its places.
    let maps = prepstick_maps::Maps::open(&stick.join("maps")).unwrap();
    let region = maps.regions().iter().find(|r| r.id == "us-ri").unwrap();
    assert_eq!(region.schema, prepstick_maps::SCHEMA_PROTOMAPS);
    assert!(!region.overview);
    assert_eq!(region.boxes, [[-71.9, 41.1, -71.1, 42.1]]);
    assert_eq!(region.gazetteer.as_ref().unwrap().place_count, 2);
    assert!(maps.in_detail(41.82, -71.41, 0.0));
    let hits = maps.search("Providence", 5).unwrap();
    assert_eq!(hits[0].name, "Providence");
    assert!(
        maps.attribution_md()
            .contains("Region add-on: Rhode Island")
    );
}
