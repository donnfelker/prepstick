//! The digital edition's install (W5): a full update file onto an empty drive. Files are
//! built with the TEST ONLY keys.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::*;
use prepstick_apply::install::{Refusal, check_target, install};
use prepstick_apply::{Choices, FakeVolume, FsKind, Hooks, InstallError, Mode, Volume};
use prepstick_common::release::{Component, Release, ReleaseFile};
use prepstick_update::builder::{BuildOptions, LauncherSource, build_update};
use prepstick_update::{Kind, UpdateFile, test_keys};

/// A small release with what a stick needs at its root.
fn stick_files_spec() -> Vec<F> {
    vec![
        f("README.txt", b"Read me".to_vec(), "app"),
        f("start-linux.sh", b"#!/bin/sh\n".to_vec(), "app"),
        f("Start Prep Stick.exe", b"MZ".to_vec(), "app"),
        f("bin/linux-x64/prepstick", vec![7u8; 3000], "app"),
        f("models/manifest.json", b"{\"version\":1}".to_vec(), "app"),
        f("models/qwen.gguf", vec![1u8; 20_000], "model-standard"),
        opt("models/big.gguf", vec![2u8; 40_000], "model-large"),
    ]
}

fn exfat(root: &Path) -> FakeVolume {
    big(root)
}

fn run_install(file: &Path, root: &Path, vol: &dyn Volume) -> Result<Outcome, InstallError> {
    install(
        file,
        root,
        &keys(),
        vol,
        &Choices::default(),
        &Hooks::default(),
        quiet(),
    )
}

use prepstick_apply::Outcome;

#[test]
fn installs_a_full_file_onto_an_empty_drive() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("DRIVE");
    fs::create_dir_all(root.join(".fseventsd")).unwrap();
    fs::write(root.join(".DS_Store"), b"").unwrap();
    let file = build(dir.path(), &Spec::full("1.2.0", stick_files_spec()));
    let out = run_install(&file, &root, &exfat(&root)).unwrap();
    assert_eq!(out.mode, Mode::Install);
    assert!(out.backup.is_none());
    for x in stick_files_spec() {
        assert_eq!(fs::read(root.join(x.path)).unwrap(), x.data, "{}", x.path);
    }
    assert_eq!(
        fs::read_to_string(root.join("VERSION")).unwrap(),
        "1.2.0\n2026-12-01\n"
    );
    assert!(root.join("data").is_dir());
    assert!(!root.join(".update").exists());
    assert!(!root.join("backups").exists());
    assert_sums_ok(&root);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &str| fs::metadata(root.join(p)).unwrap().permissions().mode() & 0o111;
        assert_eq!(mode("start-linux.sh"), 0o111);
        assert_eq!(mode("bin/linux-x64/prepstick"), 0o111);
        assert_eq!(mode("README.txt"), 0);
    }

    // Now it is a stick: a second install is refused, and the launcher on it updates it.
    let e = run_install(&file, &root, &exfat(&root)).unwrap_err();
    assert!(matches!(e, InstallError::Refused(Refusal::AlreadyStick(ref v)) if v == "1.2.0"));
}

#[test]
fn refuses_drives_that_cannot_take_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = build(dir.path(), &Spec::full("1.2.0", stick_files_spec()));
    let header = UpdateFile::open(&file).unwrap().header;

    let root = dir.path().join("DRIVE");
    fs::create_dir_all(&root).unwrap();
    let info = |fs: FsKind, total: u64| {
        let mut v = FakeVolume::new(&root, total);
        v.fs = fs;
        v.info(&root).unwrap()
    };
    assert_eq!(
        check_target(&root, &info(FsKind::ExFat, 1 << 30), &header),
        Ok(None)
    );
    assert!(
        check_target(&root, &info(FsKind::Ntfs, 1 << 30), &header)
            .unwrap()
            .unwrap()
            .contains("NTFS")
    );
    assert!(
        check_target(&root, &info(FsKind::Apfs, 1 << 30), &header)
            .unwrap()
            .is_some()
    );
    let e = check_target(&root, &info(FsKind::Fat32, 1 << 30), &header).unwrap_err();
    assert_eq!(e, Refusal::Fat32);
    assert!(e.user_message().contains("Reformat it as exFAT"));
    assert_eq!(
        check_target(&root, &info(FsKind::Ext, 1 << 30), &header).unwrap_err(),
        Refusal::Filesystem("ext4".into())
    );
    // min_stick_bytes is 1000 in test files.
    assert_eq!(
        check_target(&root, &info(FsKind::ExFat, 999), &header).unwrap_err(),
        Refusal::TooSmall {
            min: 1000,
            total: 999
        }
    );

    // A drive with the user's files on it is left alone.
    fs::write(root.join("taxes.pdf"), b"x").unwrap();
    let e = run_install(&file, &root, &exfat(&root)).unwrap_err();
    assert!(matches!(e, InstallError::Refused(Refusal::NotEmpty(ref n)) if n == &["taxes.pdf"]));
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);

    // An add-on file is not a whole stick.
    let addon = build(
        dir.path(),
        &Spec {
            kind: Kind::Addon,
            ..Spec::full("1.2.0", vec![opt("maps/x.pmtiles", b"m".to_vec(), "map-x")])
        },
    );
    let empty = dir.path().join("EMPTY");
    fs::create_dir_all(&empty).unwrap();
    let e = run_install(&addon, &empty, &exfat(&empty)).unwrap_err();
    assert!(matches!(e, InstallError::Refused(Refusal::NotFull(_))));
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);

    // A full release without launchers can't make a stick that starts.
    let bare = build(
        dir.path(),
        &Spec::full("1.2.0", vec![f("models/qwen.gguf", vec![1u8; 10], "app")]),
    );
    let e = run_install(&bare, &empty, &exfat(&empty)).unwrap_err();
    assert!(matches!(e, InstallError::Refused(Refusal::NotFull(_))));
    assert!(!empty.join("VERSION").exists());
}

#[test]
fn an_install_that_stopped_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("DRIVE");
    fs::create_dir_all(&root).unwrap();
    let file = build(dir.path(), &Spec::full("1.2.0", stick_files_spec()));
    // Pulled out after the third rename of the commit.
    let hooks = Hooks {
        fail_at: Some(prepstick_apply::FailPoint::AfterRename(3)),
        ..Hooks::default()
    };
    let e = install(
        &file,
        &root,
        &keys(),
        &exfat(&root),
        &Choices::default(),
        &hooks,
        quiet(),
    )
    .unwrap_err();
    assert!(matches!(e, InstallError::Apply(_)), "{e}");
    assert!(!root.join("VERSION").exists());
    assert!(root.join(".update/journal.json").is_file());
    // Started again with the same file, it finishes.
    run_install(&file, &root, &exfat(&root)).unwrap();
    assert!(root.join("VERSION").is_file());
    assert!(!root.join(".update").exists());
    assert_sums_ok(&root);
}

#[test]
fn a_newer_file_finishes_onto_a_drive_another_file_stopped_on() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("DRIVE");
    fs::create_dir_all(&root).unwrap();
    let old = build(dir.path(), &Spec::full("1.2.0", stick_files_spec()));
    let hooks = Hooks {
        fail_at: Some(prepstick_apply::FailPoint::AfterRename(3)),
        ..Hooks::default()
    };
    install(
        &old,
        &root,
        &keys(),
        &exfat(&root),
        &Choices::default(),
        &hooks,
        quiet(),
    )
    .unwrap_err();
    assert!(root.join(".update/journal.json").is_file());
    // The buyer downloads a newer release and starts again with it.
    let mut files = stick_files_spec();
    files.retain(|x| x.path != "models/qwen.gguf" && x.path != "README.txt");
    files.push(f("README.txt", b"Read me, 1.3".to_vec(), "app"));
    let new = build(dir.path(), &Spec::full("1.3.0", files));
    let out = run_install(&new, &root, &exfat(&root)).unwrap();
    assert_eq!(out.version, "1.3.0");
    assert!(
        fs::read_to_string(root.join("VERSION"))
            .unwrap()
            .starts_with("1.3.0\n")
    );
    assert_eq!(fs::read(root.join("README.txt")).unwrap(), b"Read me, 1.3");
    assert!(
        !root.join("models/qwen.gguf").exists(),
        "the old install's file is gone"
    );
    assert!(!root.join(".update").exists());
    assert_sums_ok(&root);
}

#[test]
fn programs_are_executable_as_soon_as_they_are_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("DRIVE");
    fs::create_dir_all(&root).unwrap();
    let file = build(dir.path(), &Spec::full("1.2.0", stick_files_spec()));
    // Stopped at the last rename: the launchers are in place, after_commit never ran.
    let hooks = Hooks {
        fail_at: Some(prepstick_apply::FailPoint::AfterRename(
            stick_files_spec().len() + 1,
        )),
        ..Hooks::default()
    };
    let _ = install(
        &file,
        &root,
        &keys(),
        &exfat(&root),
        &Choices::default(),
        &hooks,
        quiet(),
    );
    assert!(root.join("bin/linux-x64/prepstick").is_file());
    assert!(
        !root.join("VERSION").exists(),
        "stopped before after_commit"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for p in ["start-linux.sh", "bin/linux-x64/prepstick"] {
            let m = fs::metadata(root.join(p)).unwrap().permissions().mode();
            assert_eq!(m & 0o111, 0o111, "{p}");
        }
    }
}

#[test]
fn leaves_an_optional_component_out_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("DRIVE");
    fs::create_dir_all(&root).unwrap();
    let file = build(dir.path(), &Spec::full("1.2.0", stick_files_spec()));
    let choices = Choices {
        leave_out: ["model-large".to_string()].into(),
        ..Choices::default()
    };
    install(
        &file,
        &root,
        &keys(),
        &exfat(&root),
        &choices,
        &Hooks::default(),
        quiet(),
    )
    .unwrap();
    assert!(!root.join("models/big.gguf").exists());
    assert!(root.join("models/qwen.gguf").is_file());
    assert_sums_ok(&root);
}

// ---- the same stick as scripts/make-stick.sh ----

/// Every file under `dir` (dot files too), with its contents and whether it is
/// executable.
fn walk(dir: &Path) -> BTreeMap<String, (Vec<u8>, bool)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let t = e.file_type().unwrap();
            if t.is_dir() {
                stack.push(e.path());
                continue;
            }
            let rel = e
                .path()
                .strip_prefix(dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.insert(rel, (fs::read(e.path()).unwrap(), executable(&e.path())));
        }
    }
    out
}

#[cfg(unix)]
fn executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(p).unwrap().permissions().mode() & 0o100 != 0
}

#[cfg(not(unix))]
fn executable(_: &Path) -> bool {
    false
}

fn have(tool: &str) -> bool {
    Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {tool}"))
        .output()
        .is_ok_and(|o| o.status.success())
}

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

#[cfg(unix)]
fn chmod(p: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &dest);
        } else {
            fs::copy(e.path(), &dest).unwrap();
        }
    }
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

/// A 64-byte ELF header for x86-64: enough for `file` to call it a Linux binary.
fn fake_elf() -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[..8].copy_from_slice(&[0x7f, b'E', b'L', b'F', 2, 1, 1, 0]);
    b[16..18].copy_from_slice(&2u16.to_le_bytes());
    b[18..20].copy_from_slice(&0x3eu16.to_le_bytes());
    b[20..24].copy_from_slice(&1u32.to_le_bytes());
    b
}

/// A PE32+ header for x86-64: enough for `file` to call it a 64-bit Windows program.
fn fake_pe() -> Vec<u8> {
    let mut b = vec![0u8; 512];
    b[..2].copy_from_slice(b"MZ");
    b[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    b[0x40..0x44].copy_from_slice(b"PE\0\0");
    b[0x44..0x46].copy_from_slice(&0x8664u16.to_le_bytes());
    b[0x54..0x56].copy_from_slice(&0xf0u16.to_le_bytes());
    b[0x56..0x58].copy_from_slice(&0x22u16.to_le_bytes());
    b[0x58..0x5a].copy_from_slice(&0x20bu16.to_le_bytes());
    b[0x58 + 68..0x58 + 70].copy_from_slice(&3u16.to_le_bytes());
    b
}

/// The release a full update file of `image` carries: every file but `data/`,
/// `VERSION` and `SHA256SUMS` (the launcher writes those), models apart from the app.
fn release_of(image: &Path, version: &str, built: &str) -> Release {
    let mut app = Vec::new();
    let mut model = Vec::new();
    for (p, (data, _)) in walk(image) {
        if p.starts_with("data/") || p == "VERSION" || p == "SHA256SUMS" {
            continue;
        }
        let f = ReleaseFile {
            sha256: sha(&data),
            bytes: data.len() as u64,
            path: p.clone(),
        };
        if p.ends_with(".gguf") {
            model.push(f);
        } else {
            app.push(f);
        }
    }
    let comp = |id: &str, files| Component {
        id: id.into(),
        required: true,
        title: None,
        version: None,
        files,
    };
    Release {
        schema: 1,
        kind: "full".into(),
        version: version.into(),
        built: built.into(),
        min_stick_bytes: 1000,
        components: vec![comp("app", app), comp("model-standard", model)],
        remove: vec![],
        model_replacements: BTreeMap::new(),
        addons: vec![],
        filesystem_features: vec![],
        extra: Default::default(),
    }
}

/// Run the real `scripts/make-stick.sh` on small stand-in inputs (Linux and Windows
/// launchers and engines, one model, no library or maps), pack the image into a full
/// update file as `make-update` will, install it onto an empty drive, and check the
/// drive holds the same files with the same contents and executable bits, and the same
/// `SHA256SUMS` plus the line for `release.json`, which the launcher keeps on every
/// stick it updates.
#[test]
#[cfg(unix)]
fn the_installed_stick_matches_make_stick() {
    for tool in ["bash", "python3", "file", "shasum"] {
        if !have(tool) && !(tool == "shasum" && have("sha256sum")) {
            eprintln!("skipped: no {tool} on this computer");
            return;
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let repo = repo_root();

    // A copy of the scripts and packaging files they read, so the script's repo root
    // has no dev-stick/ (its library and maps would be copied).
    let fake_repo = d.join("repo");
    for s in ["make-stick.sh", "stick-sums.sh"] {
        let to = fake_repo.join("scripts").join(s);
        write(&to, &fs::read(repo.join("scripts").join(s)).unwrap());
        chmod(&to, 0o755);
    }
    write(
        &fake_repo.join("packaging/README.txt"),
        &fs::read(repo.join("packaging/README.txt")).unwrap(),
    );
    copy_tree(
        &repo.join("packaging/licenses"),
        &fake_repo.join("packaging/licenses"),
    );
    write(
        &fake_repo.join("packaging/linux/start-linux.sh"),
        &fs::read(repo.join("packaging/linux/start-linux.sh")).unwrap(),
    );

    // Stand-in inputs.
    let bin_linux = d.join("in/prepstick");
    write(&bin_linux, &fake_elf());
    chmod(&bin_linux, 0o755);
    let bin_win = d.join("in/prepstick.exe");
    write(&bin_win, &fake_pe());
    let eng = d.join("in/engines");
    let ls = eng.join("bin/linux-x64/engine-cpu-avx2/llama-server");
    write(&ls, &fake_elf());
    chmod(&ls, 0o755);
    write(
        &eng.join("bin/linux-x64/engine-cpu-avx2/libgomp.so.1"),
        b"gomp",
    );
    write(
        &eng.join("bin/windows-x64/engine-cpu-avx2/llama-server.exe"),
        &fake_pe(),
    );
    write(
        &eng.join("bin/windows-x64/engine-cpu-avx2/ggml.dll"),
        b"dll",
    );
    let vcrt = d.join("in/vcruntime");
    for n in ["MSVCP140.dll", "VCRUNTIME140.dll", "VCRUNTIME140_1.dll"] {
        write(&vcrt.join(n), n.as_bytes());
    }
    let models = d.join("in/models");
    let gguf = vec![5u8; 4096];
    write(&models.join("qwen-test.gguf"), &gguf);
    // A full manifest (crates/common/src/manifest.rs): make-update reads it to write
    // release.json.
    let manifest = serde_json::json!({
        "version": 1,
        "repair_url": "https://updates.prepstick.ai",
        "models": [{
            "id": "qwen-test",
            "display_name": "Qwen Test",
            "file": "qwen-test.gguf",
            "tier": "standard",
            "size_bytes": gguf.len(),
            "sha256": sha(&gguf),
            "license": "Apache-2.0",
            "context_length": 16384,
        }]
    });
    write(
        &models.join("manifest.json"),
        manifest.to_string().as_bytes(),
    );

    // make-stick.sh writes release.json with make-update (W2). Use the workspace's built
    // binary when there is one (`cargo build --workspace` makes it), so the stick's own
    // release.json is the one checked below; without it the test writes one itself.
    let make_update = ["release", "debug"]
        .iter()
        .map(|p| repo.join("target").join(p).join("make-update"))
        .find(|p| p.is_file());
    write(
        &fake_repo.join("packaging/update/history.json"),
        &fs::read(repo.join("packaging/update/history.json")).unwrap(),
    );

    let image = d.join("image");
    let mut make_stick = Command::new("bash");
    make_stick.arg(fake_repo.join("scripts/make-stick.sh"));
    if let Some(m) = &make_update {
        make_stick.args(["--make-update".as_ref(), m.as_os_str()]);
    }
    let out = make_stick
        .args(["--out".as_ref(), image.as_os_str()])
        .args(["--bin-linux".as_ref(), bin_linux.as_os_str()])
        .args(["--bin-windows".as_ref(), bin_win.as_os_str()])
        .args(["--engines".as_ref(), eng.as_os_str()])
        .args(["--vcruntime".as_ref(), vcrt.as_os_str()])
        .args(["--models".as_ref(), models.as_os_str()])
        .args(["--version", "1.2.0", "--allow-unvetted-models"])
        .args(["--gate".as_ref(), d.join("no-gate.json").as_os_str()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "make-stick.sh failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Pack it as a full update file.
    let version_file = fs::read_to_string(image.join("VERSION")).unwrap();
    let built = version_file.lines().nth(1).unwrap().to_string();
    // make-stick.sh writes release.json itself when make-update is built (W2); without
    // it, write the one make-update would.
    let release = match fs::read(image.join("release.json")) {
        Ok(b) => Release::parse(&b).unwrap(),
        Err(_) => release_of(&image, "1.2.0", &built),
    };
    let image_has_release = image.join("release.json").is_file();
    let src = d.join("src");
    for (p, (data, _)) in walk(&image) {
        if p.starts_with("data/") || p == "VERSION" || p == "SHA256SUMS" {
            continue;
        }
        write(&src.join(&p), &data);
    }
    write(&src.join("release.json"), release.to_json().as_bytes());
    let mut o = BuildOptions::new("1.2.0");
    o.released = built.clone();
    o.components = release.components.iter().map(|c| c.id.clone()).collect();
    o.chunk_size = 64 * 1024;
    o.min_stick_bytes = 1000;
    o.launchers = vec![LauncherSource {
        platform: prepstick_update::this_platform(),
        name: "prepstick".into(),
        source: bin_linux.clone(),
    }];
    o.signing = vec![(test_keys::signing_id(1), test_keys::signing(1))];
    o.recipients = vec![(test_keys::launcher_id(1), test_keys::launcher(1))];
    let file = d.join("PrepStick-1.2.0.prepstick-update");
    build_update(&src, &o, &file).unwrap();

    // Install onto an empty drive.
    let drive = d.join("DRIVE");
    fs::create_dir_all(&drive).unwrap();
    run_install(&file, &drive, &exfat(&drive)).unwrap();

    let want = walk(&image);
    // The image is a real make-stick layout.
    for p in [
        "README.txt",
        "Start Prep Stick.exe",
        "bin/linux-x64/VERSION",
        "bin/windows-x64/engine-cpu-avx2/MSVCP140.dll",
        "maps/README.txt",
        ".metadata_never_index",
        ".fseventsd/no_log",
        "licenses/Apache-2.0.txt",
    ] {
        assert!(want.contains_key(p), "make-stick.sh wrote no {p}");
    }
    assert!(want["start-linux.sh"].1 && want["bin/linux-x64/prepstick"].1);
    let mut got = walk(&drive);
    let release_json = if image_has_release {
        got["release.json"].clone()
    } else {
        got.remove("release.json")
            .expect("release.json on the stick")
    };
    assert_eq!(
        Release::parse(&release_json.0).unwrap().version,
        release.version
    );
    let sums = |m: &BTreeMap<String, (Vec<u8>, bool)>| {
        String::from_utf8(m["SHA256SUMS"].0.clone()).unwrap()
    };
    let got_sums: String = sums(&got)
        .lines()
        .filter(|l| image_has_release || !l.ends_with("  ./release.json"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(got_sums, sums(&want), "SHA256SUMS");
    let names = |m: &BTreeMap<String, (Vec<u8>, bool)>| m.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(&got), names(&want), "the same files");
    for (p, (data, exec)) in &want {
        if p == "SHA256SUMS" {
            continue;
        }
        let (gdata, gexec) = &got[p];
        assert!(gdata == data, "{p} differs");
        assert_eq!(gexec, exec, "{p} executable bit");
    }
    assert!(drive.join("data").is_dir() && image.join("data").is_dir());
    assert_eq!(fs::read_dir(drive.join("data")).unwrap().count(), 0);

    // The stick checks out with the same script a flashed stick is checked with.
    let check = Command::new("bash")
        .arg(fake_repo.join("scripts/stick-sums.sh"))
        .arg("--check")
        .arg(&drive)
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
}
