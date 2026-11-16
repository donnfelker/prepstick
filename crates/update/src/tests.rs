//! End-to-end tests: files built by `builder` with TEST ONLY keys, read back by the
//! frozen reader.

use std::io::Read;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::builder::{BuildOptions, LauncherSource, build_update};
use crate::format::{Kind, UpdateFile};
use crate::test_keys::{keys, launcher, launcher_id, signing, signing_id};
use crate::{Action, Location, UpdateError, Version, find_updates, hand_off, this_platform};

const LAUNCHER_BYTES: &[u8] = b"#!/bin/sh\necho new launcher\n";

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("models")).unwrap();
        std::fs::write(src.join("release.json"), br#"{"version":"1.1.0"}"#).unwrap();
        std::fs::write(src.join("README.txt"), b"Prep Stick\n").unwrap();
        std::fs::write(src.join("models/manifest.json"), b"{\"version\":1}").unwrap();
        std::fs::write(dir.path().join("launcher-bin"), LAUNCHER_BYTES).unwrap();
        Self { dir }
    }
    fn src(&self) -> PathBuf {
        self.dir.path().join("src")
    }
    fn opts(&self, version: &str) -> BuildOptions {
        let mut o = BuildOptions::new(version);
        o.signing = vec![(signing_id(1), signing(1))];
        o.recipients = vec![(launcher_id(1), launcher(1))];
        o.launchers = vec![
            LauncherSource {
                platform: "plan9-mips".into(),
                name: "prepstick".into(),
                source: self.dir.path().join("README-not-a-launcher"),
            },
            LauncherSource {
                platform: this_platform(),
                name: if cfg!(windows) {
                    "prepstick.exe"
                } else {
                    "prepstick"
                }
                .into(),
                source: self.dir.path().join("launcher-bin"),
            },
        ];
        std::fs::write(self.dir.path().join("README-not-a-launcher"), b"other os").unwrap();
        o
    }
    fn build(&self, name: &str, opts: &BuildOptions) -> PathBuf {
        let out = self.dir.path().join(name);
        build_update(&self.src(), opts, &out).unwrap();
        out
    }
}

/// Read every tar entry: (path, bytes), then finish.
fn read_all(path: &Path, k: &crate::Keys) -> Result<Vec<(String, Vec<u8>)>, UpdateError> {
    let v = UpdateFile::open(path)?.verify(k)?;
    let key = v.unwrap_key(k)?;
    let mut body = v.body(&key)?;
    let mut out = Vec::new();
    {
        let mut ar = tar::Archive::new(&mut body);
        for e in ar.entries().map_err(UpdateError::from_io)? {
            let mut e = e.map_err(UpdateError::from_io)?;
            let p = e.path().unwrap().to_string_lossy().into_owned();
            let mut data = Vec::new();
            e.read_to_end(&mut data).map_err(UpdateError::from_io)?;
            out.push((p, data));
        }
    }
    body.finish()?;
    Ok(out)
}

fn damaged(r: Result<impl std::fmt::Debug, UpdateError>) -> String {
    match r {
        Err(UpdateError::Damaged(why)) => why,
        other => panic!("expected Damaged, got {other:?}"),
    }
}

fn edit(path: &Path, f: impl FnOnce(&mut Vec<u8>)) {
    let mut b = std::fs::read(path).unwrap();
    f(&mut b);
    std::fs::write(path, b).unwrap();
}

#[test]
fn round_trip() {
    let fx = Fixture::new();
    let file = fx.build("a.prepstick-update", &fx.opts("1.1.0"));
    let entries = read_all(&file, &keys(&[1], &[1])).unwrap();
    let names: Vec<_> = entries.iter().map(|(p, _)| p.as_str()).collect();
    let mine = format!("launcher/{}/", this_platform());
    assert_eq!(names[0], "launcher/plan9-mips/prepstick");
    assert!(names[1].starts_with(&mine));
    assert_eq!(names[2], "release.json");
    assert!(names.contains(&"README.txt"));
    assert!(names.contains(&"models/manifest.json"));
    assert_eq!(entries[1].1, LAUNCHER_BYTES);

    let f = UpdateFile::open(&file).unwrap();
    assert_eq!(f.header.version, "1.1.0");
    assert_eq!(f.header.kind, Kind::Full);
    assert_eq!(f.header.entries_first, "launcher/plan9-mips/prepstick");
    assert_eq!(f.header.signing_key_ids, vec![signing_id(1)]);
    assert_eq!(f.header.recipients.len(), 1);
}

#[test]
fn header_opens_without_keys() {
    let fx = Fixture::new();
    let file = fx.build("a.prepstick-update", &fx.opts("1.1.0"));
    let f = UpdateFile::open(&file).unwrap();
    assert_eq!(f.version(), "1.1.0".parse::<Version>().unwrap());
    // A dev build (no keys) can show the version but never opens the file.
    assert!(matches!(
        f.verify(&crate::Keys::default()),
        Err(UpdateError::NoKeys)
    ));
}

#[test]
fn tampered_header_is_refused() {
    let fx = Fixture::new();
    let file = fx.build("a.prepstick-update", &fx.opts("1.1.0"));
    edit(&file, |b| {
        let at = b
            .windows(17)
            .position(|w| w == br#""version":"1.1.0""#)
            .unwrap();
        b[at + 13] = b'9';
    });
    let f = UpdateFile::open(&file).unwrap();
    assert_eq!(f.header.version, "1.9.0");
    let e = f.verify(&keys(&[1], &[1])).unwrap_err();
    assert!(matches!(e, UpdateError::UntrustedSignature));
    assert_eq!(
        e.user_message(),
        "This file isn't a Prep Stick update, or it's damaged. Download it again."
    );
}

#[test]
fn tampered_signature_is_refused() {
    let fx = Fixture::new();
    let file = fx.build("a.prepstick-update", &fx.opts("1.1.0"));
    let off = UpdateFile::open(&file).unwrap().body_offset() as usize;
    edit(&file, |b| b[off - 1] ^= 1);
    let e = UpdateFile::open(&file).unwrap().verify(&keys(&[1], &[1]));
    assert!(matches!(e, Err(UpdateError::UntrustedSignature)));
}

#[test]
fn tampered_chunk_fails_at_that_chunk() {
    let fx = Fixture::new();
    let mut o = fx.opts("1.1.0");
    o.chunk_size = 1024;
    let file = fx.build("a.prepstick-update", &o);
    let off = UpdateFile::open(&file).unwrap().body_offset() as usize;
    // Byte 100 of chunk 2.
    edit(&file, |b| b[off + 2 * (1024 + 16) + 100] ^= 0x40);
    let why = damaged(read_all(&file, &keys(&[1], &[1])));
    assert!(why.contains("chunk 2"), "{why}");
}

#[test]
fn reordered_chunks_fail() {
    let fx = Fixture::new();
    let mut o = fx.opts("1.1.0");
    o.chunk_size = 1024;
    let file = fx.build("a.prepstick-update", &o);
    let f = UpdateFile::open(&file).unwrap();
    assert!(f.header.body_bytes > 4 * 1040, "needs several chunks");
    let off = f.body_offset() as usize;
    edit(&file, |b| {
        let (c1, c2) = (off + 1040, off + 2 * 1040);
        let one: Vec<u8> = b[c1..c1 + 1040].to_vec();
        let two: Vec<u8> = b[c2..c2 + 1040].to_vec();
        b[c1..c1 + 1040].copy_from_slice(&two);
        b[c2..c2 + 1040].copy_from_slice(&one);
    });
    let why = damaged(read_all(&file, &keys(&[1], &[1])));
    assert!(why.contains("chunk 1 failed"), "{why}");
}

#[test]
fn truncated_file_is_refused() {
    let fx = Fixture::new();
    let mut o = fx.opts("1.1.0");
    o.chunk_size = 1024;
    let file = fx.build("a.prepstick-update", &o);
    let len = std::fs::metadata(&file).unwrap().len() as usize;
    // Cut one byte, then a whole chunk: open refuses both before any key is used.
    edit(&file, |b| b.truncate(len - 1));
    damaged(UpdateFile::open(&file));
    edit(&file, |b| b.truncate(len - 1040));
    damaged(UpdateFile::open(&file));
    // Extra bytes after the body are refused too.
    edit(&file, |b| b.extend_from_slice(&[0u8; 1041]));
    damaged(UpdateFile::open(&file));
    // A file cut inside the header.
    edit(&file, |b| b.truncate(40));
    damaged(UpdateFile::open(&file));
}

#[test]
fn file_shortened_after_open_fails_while_reading() {
    let fx = Fixture::new();
    let mut o = fx.opts("1.1.0");
    o.chunk_size = 1024;
    let file = fx.build("a.prepstick-update", &o);
    let k = keys(&[1], &[1]);
    let v = UpdateFile::open(&file).unwrap().verify(&k).unwrap();
    let key = v.unwrap_key(&k).unwrap();
    let len = std::fs::metadata(&file).unwrap().len();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(len - 2000)
        .unwrap();
    let why = damaged(v.body(&key).unwrap().finish());
    assert!(why.contains("ends inside chunk"), "{why}");
}

#[test]
fn body_hash_is_checked_at_the_end() {
    let fx = Fixture::new();
    let mut o = fx.opts("1.1.0");
    o.body_sha256_override = Some("00".repeat(32));
    let file = fx.build("a.prepstick-update", &o);
    let k = keys(&[1], &[1]);
    let v = UpdateFile::open(&file).unwrap().verify(&k).unwrap();
    let key = v.unwrap_key(&k).unwrap();
    let mut body = v.body(&key).unwrap();
    // Every chunk opens (the key is right); only the signed hash catches this.
    let mut sink = Vec::new();
    let e = body.read_to_end(&mut sink).unwrap_err();
    let why = damaged(Err::<(), _>(UpdateError::from_io(e)));
    assert!(why.contains("signed hash"), "{why}");
    assert!(!body.verified());
}

#[test]
fn unknown_signing_key_is_refused() {
    let fx = Fixture::new();
    let file = fx.build("a.prepstick-update", &fx.opts("1.1.0"));
    let e = UpdateFile::open(&file).unwrap().verify(&keys(&[2], &[1]));
    assert!(matches!(e, Err(UpdateError::UntrustedSignature)));
}

#[test]
fn unknown_key_ids_are_ignored_when_a_trusted_one_signs() {
    let fx = Fixture::new();
    let mut o = fx.opts("1.1.0");
    o.signing = vec![(signing_id(9), signing(9)), (signing_id(1), signing(1))];
    let file = fx.build("a.prepstick-update", &o);
    read_all(&file, &keys(&[1], &[1])).unwrap();
    // A signature under a trusted id made with the wrong key does not count.
    let mut o = fx.opts("1.1.0");
    o.signing = vec![(signing_id(1), signing(2))];
    let file = fx.build("b.prepstick-update", &o);
    assert!(matches!(
        UpdateFile::open(&file).unwrap().verify(&keys(&[1], &[1])),
        Err(UpdateError::UntrustedSignature)
    ));
}

#[test]
fn no_recipient_for_this_launcher() {
    let fx = Fixture::new();
    let file = fx.build("a.prepstick-update", &fx.opts("1.1.0"));
    let k = keys(&[1], &[2]);
    let v = UpdateFile::open(&file).unwrap().verify(&k).unwrap();
    let e = v.unwrap_key(&k).unwrap_err();
    assert!(matches!(e, UpdateError::NotForThisLauncher));
    assert_eq!(e.code(), "not_for_this_launcher");
}

#[test]
fn wrapped_key_under_another_id_does_not_open() {
    // Recipient listed under id 1 but wrapped with key 2: the id is bound into the AAD
    // and the key is wrong, so it is refused as damaged.
    let fx = Fixture::new();
    let mut o = fx.opts("1.1.0");
    o.recipients = vec![(launcher_id(1), launcher(2))];
    let file = fx.build("a.prepstick-update", &o);
    let k = keys(&[1], &[1]);
    let v = UpdateFile::open(&file).unwrap().verify(&k).unwrap();
    damaged(v.unwrap_key(&k));
}

#[test]
fn old_and_new_keys_both_work() {
    let fx = Fixture::new();
    let mut o = fx.opts("1.1.0");
    o.signing = vec![(signing_id(2), signing(2)), (signing_id(1), signing(1))];
    o.recipients = vec![
        (launcher_id(1), launcher(1)),
        (launcher_id(2), launcher(2)),
        (launcher_id(3), launcher(3)),
    ];
    let file = fx.build("a.prepstick-update", &o);
    // A 2026 launcher (old keys), a later one (new keys), and a mix.
    for k in [keys(&[1], &[1]), keys(&[2], &[2]), keys(&[2, 1], &[3])] {
        assert_eq!(read_all(&file, &k).unwrap().len(), 5);
    }
    let h = UpdateFile::open(&file).unwrap().header;
    assert_eq!(h.signing_key_ids, vec![signing_id(2), signing_id(1)]);
}

#[test]
fn several_mib_stream_in_small_chunks() {
    let fx = Fixture::new();
    let mut big = vec![0u8; 5 * 1024 * 1024 + 123];
    rand::fill(&mut big[..]);
    std::fs::write(fx.src().join("models/big.gguf"), &big).unwrap();
    let want = hex::encode(Sha256::digest(&big));
    drop(big);
    for chunk in [4096u32, crate::format::DEFAULT_CHUNK_SIZE] {
        let mut o = fx.opts("1.1.0");
        o.chunk_size = chunk;
        let file = fx.build(&format!("big-{chunk}.prepstick-update"), &o);
        let k = keys(&[1], &[1]);
        let v = UpdateFile::open(&file).unwrap().verify(&k).unwrap();
        let chunks = crate::format::Layout::from_header(v.header())
            .unwrap()
            .chunk_count;
        if chunk == 4096 {
            assert!(chunks > 1200, "{chunks}");
        }
        let key = v.unwrap_key(&k).unwrap();
        let mut body = v.body(&key).unwrap();
        let mut got = None;
        {
            let mut ar = tar::Archive::new(&mut body);
            for e in ar.entries().unwrap() {
                let mut e = e.unwrap();
                if e.path().unwrap().ends_with("big.gguf") {
                    got = Some(crate::builder::sha256_read(&mut e).unwrap().0);
                }
            }
        }
        // One chunk (plus its tag) in memory at a time, whatever the file's size.
        assert!(
            body.buffered_capacity() <= 3 * (chunk as usize + 16),
            "{}",
            body.buffered_capacity()
        );
        body.finish().unwrap();
        assert_eq!(got.as_deref(), Some(want.as_str()));
    }
}

#[test]
fn newer_format_and_other_files() {
    let fx = Fixture::new();
    let mut o = fx.opts("1.1.0");
    o.format_version = 2;
    let file = fx.build("a.prepstick-update", &o);
    let e = UpdateFile::open(&file).unwrap_err();
    assert!(matches!(e, UpdateError::NewerFormat(2)));
    assert_eq!(
        e.user_message(),
        "This update needs a newer Prep Stick launcher. Download the bridge update from the download page."
    );
    let other = fx.dir.path().join("x.prepstick-update");
    std::fs::write(&other, b"PK\x03\x04 a zip, renamed").unwrap();
    assert!(matches!(
        UpdateFile::open(&other),
        Err(UpdateError::NotAnUpdate)
    ));
    std::fs::write(&other, b"").unwrap();
    assert!(matches!(
        UpdateFile::open(&other),
        Err(UpdateError::NotAnUpdate)
    ));
}

#[test]
fn unknown_header_fields_are_kept() {
    let fx = Fixture::new();
    let file = fx.build("a.prepstick-update", &fx.opts("1.1.0"));
    let h = UpdateFile::open(&file).unwrap().header;
    let mut v = serde_json::to_value(&h).unwrap();
    v["added_in_2029"] = serde_json::json!({"x": 1});
    v["kind"] = serde_json::json!("patch");
    let back: crate::Header = serde_json::from_value(v).unwrap();
    assert_eq!(back.kind, Kind::Unknown);
    assert!(back.extra.contains_key("added_in_2029"));
}

#[test]
fn hand_off_writes_the_new_launcher() {
    let fx = Fixture::new();
    let file = fx.build("a.prepstick-update", &fx.opts("1.1.0"));
    let temp = fx.dir.path().join("tmp");
    std::fs::create_dir(&temp).unwrap();
    let stick = fx.dir.path().join("stick");
    let h = hand_off(&file, &stick, &keys(&[1], &[1]), &this_platform(), &temp).unwrap();
    assert!(h.program.starts_with(&temp));
    assert_eq!(std::fs::read(&h.program).unwrap(), LAUNCHER_BYTES);
    assert_eq!(
        h.args,
        vec![
            std::ffi::OsString::from("--apply"),
            file.clone().into_os_string(),
            "--stick-root".into(),
            stick.clone().into_os_string(),
        ]
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&h.program).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let dir_mode = std::fs::metadata(&h.temp_dir).unwrap().permissions().mode();
        assert_eq!(dir_mode & 0o777, 0o700);
    }
    let cmd = h.command();
    assert_eq!(cmd.get_program(), h.program.as_os_str());
}

#[test]
fn hand_off_refusals() {
    let fx = Fixture::new();
    let temp = fx.dir.path().join("tmp");
    std::fs::create_dir(&temp).unwrap();
    let stick = fx.dir.path().join("stick");
    let file = fx.build("a.prepstick-update", &fx.opts("1.1.0"));
    let e = hand_off(&file, &stick, &keys(&[1], &[1]), "beos-ppc", &temp).unwrap_err();
    assert!(matches!(e, UpdateError::NoLauncherForPlatform(_)));
    let e = hand_off(&file, &stick, &keys(&[2], &[1]), &this_platform(), &temp).unwrap_err();
    assert!(matches!(e, UpdateError::UntrustedSignature));

    // A launcher that does not match its signed hash is not left behind.
    let mut o = fx.opts("1.1.0");
    o.launcher_sha256_override = Some("ab".repeat(32));
    let file = fx.build("b.prepstick-update", &o);
    let why = damaged(hand_off(
        &file,
        &stick,
        &keys(&[1], &[1]),
        &this_platform(),
        &temp,
    ));
    assert!(why.contains("signed hash"), "{why}");
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 0);
}

#[test]
fn finds_updates_in_three_places() {
    let fx = Fixture::new();
    let stick = fx.dir.path().join("stick");
    let downloads = fx.dir.path().join("Downloads");
    std::fs::create_dir_all(stick.join("updates")).unwrap();
    std::fs::create_dir_all(&downloads).unwrap();
    let put = |name: &str, dir: &Path, o: &BuildOptions| {
        let f = fx.build(name, o);
        std::fs::rename(&f, dir.join(name)).unwrap();
    };
    put(
        "PrepStick-1.1.0.prepstick-update",
        &stick,
        &fx.opts("1.1.0"),
    );
    put(
        "PrepStick-1.2.0.prepstick-update",
        &stick.join("updates"),
        &fx.opts("1.2.0"),
    );
    put(
        "PrepStick-0.9.0.prepstick-update",
        &downloads,
        &fx.opts("0.9.0"),
    );
    put(
        "PrepStick-1.0.0 (1).PREPSTICK-UPDATE",
        &downloads,
        &fx.opts("1.0.0"),
    );
    let mut addon = fx.opts("1.2.0");
    addon.kind = Kind::Addon;
    addon.components = vec!["wikipedia-full".into()];
    addon.launchers.clear();
    put(
        "PrepStick-addon-wikipedia-full-2026-12.prepstick-update",
        &downloads,
        &addon,
    );
    let mut v2 = fx.opts("2.0.0");
    v2.format_version = 2;
    put("PrepStick-2.0.0.prepstick-update", &downloads, &v2);
    std::fs::write(downloads.join("broken.prepstick-update"), b"nope").unwrap();
    std::fs::write(
        downloads.join("._PrepStick-1.1.0.prepstick-update"),
        b"apple double",
    )
    .unwrap();
    std::fs::write(downloads.join("PrepStick-1.3.0.zip"), b"not ours").unwrap();
    std::fs::create_dir(downloads.join("folder.prepstick-update")).unwrap();

    let stick_version: Version = "1.0.0".parse().unwrap();
    let scan = find_updates(&stick, Some(&downloads), &stick_version, &keys(&[1], &[1]));
    let row = |name: &str| {
        scan.found
            .iter()
            .find(|f| f.file_name() == name)
            .unwrap_or_else(|| panic!("{name} not found"))
    };
    assert_eq!(scan.found.len(), 7, "{:#?}", scan.found);
    let full = scan.full().unwrap();
    assert_eq!(full.file_name(), "PrepStick-1.2.0.prepstick-update");
    assert_eq!(full.location, Location::StickUpdates);
    assert_eq!(full.action, Action::Update);
    assert_eq!(
        row("PrepStick-1.1.0.prepstick-update").action,
        Action::Update
    );
    assert_eq!(
        row("PrepStick-1.0.0 (1).PREPSTICK-UPDATE").action,
        Action::Repair
    );
    let older = row("PrepStick-0.9.0.prepstick-update");
    assert_eq!(older.action.code(), "older");
    assert_eq!(
        older.action.message(),
        Some("This stick is newer (1.0.0) than this update (0.9.0).")
    );
    assert_eq!(older.location, Location::Downloads);
    assert_eq!(
        row("PrepStick-2.0.0.prepstick-update").action.code(),
        "needs_newer_launcher"
    );
    assert!(row("PrepStick-2.0.0.prepstick-update").header.is_none());
    assert_eq!(row("broken.prepstick-update").action.code(), "damaged");
    assert_eq!(scan.addons.len(), 1);
    assert_eq!(
        scan.found[scan.addons[0]].file_name(),
        "PrepStick-addon-wikipedia-full-2026-12.prepstick-update"
    );

    // A dev build (no keys) still lists the files but offers nothing.
    let scan = find_updates(
        &stick,
        Some(&downloads),
        &stick_version,
        &crate::Keys::default(),
    );
    assert!(scan.full.is_none());
    assert_eq!(
        row_code(&scan, "PrepStick-1.2.0.prepstick-update"),
        "no_keys"
    );

    // Nothing anywhere: an empty scan, start-up unchanged.
    let empty = fx.dir.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let scan = find_updates(&empty, None, &stick_version, &keys(&[1], &[1]));
    assert!(scan.found.is_empty() && scan.full.is_none());
}

fn row_code(scan: &crate::Scan, name: &str) -> String {
    scan.found
        .iter()
        .find(|f| f.file_name() == name)
        .unwrap()
        .action
        .code()
        .to_string()
}
