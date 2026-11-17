//! End-to-end tests of applying update files, built with the TEST ONLY keys.

mod common;

use std::fs;
use std::path::Path;

use common::*;
use prepstick_apply::journal::{self, JournalState};
use prepstick_apply::{
    ApplyError, BackupChoice, Choices, FailPoint, FakeVolume, FsKind, Hooks, Mode, SpaceCase,
    prepare, resume,
};
use prepstick_update::Kind;

fn old_files() -> Vec<F> {
    vec![
        f("models/manifest.json", "manifest v1", "app"),
        f("models/qwen.gguf", vec![1u8; 300_000], "model-standard"),
        f(
            "library/index/essentials.sqlite",
            vec![2u8; 50_000],
            "library-essentials",
        ),
        f("bin/linux-x64/engine-cpu/llama-server", "engine v1", "app"),
        f("bin/linux-x64/prepstick", "launcher v1", "app"),
        f("Start Prep Stick.exe", "win launcher v1", "app"),
        f("models/old.gguf", vec![3u8; 1000], "model-old"),
        f("README.txt", "readme", "app"),
    ]
}

fn new_files() -> Vec<F> {
    vec![
        f("models/manifest.json", "manifest v2", "app"),
        f("models/qwen.gguf", vec![1u8; 300_000], "model-standard"),
        f(
            "library/index/essentials.sqlite",
            vec![4u8; 50_000],
            "library-essentials",
        ),
        f("bin/linux-x64/engine-cpu/llama-server", "engine v2", "app"),
        f("bin/linux-x64/prepstick", "launcher v2", "app"),
        f("Start Prep Stick.exe", "win launcher v2", "app"),
        f("maps/new.pmtiles", vec![5u8; 20_000], "app"),
        f("README.txt", "readme", "app"),
    ]
}

fn new_spec() -> Spec<'static> {
    let mut s = Spec::full("1.1.0", new_files());
    s.remove = vec!["models/old.gguf"];
    s
}

struct Fx {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    file: std::path::PathBuf,
}

fn fixture() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    make_stick(&root, "1.0.0", &old_files());
    let downloads = dir.path().join("Downloads");
    fs::create_dir_all(&downloads).unwrap();
    let file = build(&downloads, &new_spec());
    Fx {
        _dir: dir,
        root,
        file,
    }
}

/// What a stick looks like after the update, outside data/ and backups/.
fn assert_updated(root: &Path) {
    let files = stick_files(root);
    for x in new_files() {
        assert_eq!(files.get(x.path), Some(&x.data), "{}", x.path);
    }
    assert!(!root.join("models/old.gguf").exists());
    assert_eq!(
        fs::read_to_string(root.join("VERSION")).unwrap(),
        "1.1.0\n2026-12-01\n"
    );
    assert!(!root.join(".update").exists(), "no .update left");
    assert_sums_ok(root);
    let mut expect: Vec<&str> = new_files().iter().map(|x| x.path).collect();
    expect.extend(["VERSION", "SHA256SUMS", "release.json"]);
    expect.sort();
    let got: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(got, expect);
    // Data is kept.
    assert_eq!(fs::read(root.join("data/app.sqlite")).unwrap(), b"my chats");
    assert!(root.join("data/images/c1/photo.jpg").exists());
}

fn assert_untouched(root: &Path, before: &std::collections::BTreeMap<String, Vec<u8>>) {
    let now: std::collections::BTreeMap<_, _> = stick_files(root)
        .into_iter()
        .filter(|(p, _)| !p.starts_with(".update/"))
        .collect();
    assert_eq!(&now, before, "the stick is still the old one");
}

#[test]
fn full_update_writes_changed_files_and_keeps_data() {
    let fx = fixture();
    let p = prep(&fx.file, &fx.root);
    assert_eq!(p.mode, Mode::Update);
    let plan = p.plan(&Choices::default(), &big(&fx.root)).unwrap();
    assert_eq!(plan.case, SpaceCase::Enough);
    // The model did not change; SHA256SUMS vouched for it, so it was not even hashed.
    assert!(!plan.writes.iter().any(|w| w.path == "models/qwen.gguf"));
    assert_eq!(plan.write_files, 6);
    assert_eq!(plan.deletes_after, vec!["models/old.gguf".to_string()]);
    let out = p
        .run(
            &plan,
            &Choices::default(),
            &big(&fx.root),
            &Hooks::default(),
            quiet(),
        )
        .unwrap();
    assert_eq!(out.version, "1.1.0");
    assert_updated(&fx.root);

    // The backup holds data/ as it was.
    let b = out.backup.unwrap();
    assert_eq!(b, fx.root.join("backups/pre-update-1.0.0-1.1.0"));
    assert_eq!(fs::read(b.join("app.sqlite")).unwrap(), b"my chats");
    assert!(b.join("images/c1/photo.jpg").exists());

    // The update file in Downloads stays; the saved model follows model_replacements.
    assert!(fx.file.exists());
    assert!(!out.deleted_update_file);
    let settings = fs::read_to_string(fx.root.join("data/settings.json")).unwrap();
    assert!(
        settings.contains("qwen-new") && settings.contains("dark"),
        "{settings}"
    );

    // The stick's release.json is the new one.
    let r =
        prepstick_common::Release::parse(&fs::read(fx.root.join("release.json")).unwrap()).unwrap();
    assert_eq!(r.version, "1.1.0");
    assert!(r.component("model-old").is_none());
}

#[test]
fn update_file_on_the_stick_is_deleted_after() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    make_stick(&root, "1.0.0", &old_files());
    let updates = root.join("updates");
    fs::create_dir_all(&updates).unwrap();
    let file = build(&updates, &new_spec());
    write_stick_sums(&root);
    let out = apply(
        &file,
        &root,
        &big(&root),
        &Choices::default(),
        &Hooks::default(),
    )
    .unwrap();
    assert!(out.deleted_update_file);
    assert!(!file.exists());
}

#[test]
fn interrupted_at_every_commit_step_resumes_without_the_update_file() {
    let mut steps_seen = 0;
    for i in 0..64 {
        for point in [FailPoint::BeforeStep(i), FailPoint::AfterRename(i)] {
            let fx = fixture();
            match apply(
                &fx.file,
                &fx.root,
                &big(&fx.root),
                &Choices::default(),
                &Hooks::fail_at(point),
            ) {
                Err(ApplyError::Injected(_)) => {}
                Ok(_) => {
                    assert!(i > 0);
                    assert!(steps_seen >= 9, "every commit step was tried");
                    return;
                }
                Err(e) => panic!("{point:?}: {e}"),
            }
            steps_seen = i + 1;
            // A stop mid-commit leaves the journal, with every file staged.
            assert!(matches!(
                journal::state(&fx.root),
                JournalState::Resumable(_)
            ));
            // The update file is gone (the user deleted it): the staged files suffice.
            fs::remove_file(&fx.file).unwrap();
            let j = resume(&fx.root, &Hooks::default(), quiet())
                .unwrap()
                .unwrap();
            assert_eq!(j.to, "1.1.0");
            assert_updated(&fx.root);
            // Nothing left to resume.
            assert!(
                resume(&fx.root, &Hooks::default(), quiet())
                    .unwrap()
                    .is_none()
            );
        }
    }
    panic!("never got past the commit");
}

#[test]
fn interrupted_before_the_journal_or_in_cleanup() {
    // Before the journal: nothing is committed, the stick is the old one and starts.
    let fx = fixture();
    let before = stick_files(&fx.root);
    let e = apply(
        &fx.file,
        &fx.root,
        &big(&fx.root),
        &Choices::default(),
        &Hooks::fail_at(FailPoint::BeforeJournal),
    )
    .unwrap_err();
    assert!(matches!(e, ApplyError::Injected(_)));
    assert!(matches!(journal::state(&fx.root), JournalState::None));
    assert_untouched(&fx.root, &before);
    // Running again reuses the staged files.
    apply(
        &fx.file,
        &fx.root,
        &big(&fx.root),
        &Choices::default(),
        &Hooks::default(),
    )
    .unwrap();
    assert_updated(&fx.root);

    // In the cleanup: the journal says committed; resume finishes the cleanup.
    let fx = fixture();
    apply(
        &fx.file,
        &fx.root,
        &big(&fx.root),
        &Choices::default(),
        &Hooks::fail_at(FailPoint::Cleanup),
    )
    .unwrap_err();
    let JournalState::Resumable(j) = journal::state(&fx.root) else {
        panic!("journal")
    };
    assert!(j.committed);
    resume(&fx.root, &Hooks::default(), quiet()).unwrap();
    assert_updated(&fx.root);
}

#[test]
fn interrupted_while_extracting_leaves_the_old_stick() {
    for k in 1..=6 {
        let fx = fixture();
        let before = stick_files(&fx.root);
        let e = apply(
            &fx.file,
            &fx.root,
            &big(&fx.root),
            &Choices::default(),
            &Hooks::fail_at(FailPoint::AfterExtracted(k)),
        )
        .unwrap_err();
        assert!(matches!(e, ApplyError::Injected(_)), "{e}");
        assert!(matches!(journal::state(&fx.root), JournalState::None));
        assert_untouched(&fx.root, &before);
        apply(
            &fx.file,
            &fx.root,
            &big(&fx.root),
            &Choices::default(),
            &Hooks::default(),
        )
        .unwrap();
        assert_updated(&fx.root);
    }
}

#[test]
fn bad_signature_and_unknown_keys_are_refused() {
    let fx = fixture();
    // A signature byte flipped. The header is 14 + header_len bytes in; the signature is
    // the last 64 bytes before the body.
    let mut bytes = fs::read(&fx.file).unwrap();
    let opened = prepstick_update::UpdateFile::open(&fx.file).unwrap();
    let sig_end = opened.body_offset() as usize;
    bytes[sig_end - 10] ^= 0x01;
    let bad = fx.file.with_file_name("bad.prepstick-update");
    fs::write(&bad, &bytes).unwrap();
    let e = prepare(&bad, &fx.root, &keys(), quiet()).unwrap_err();
    assert_eq!(e.code(), "damaged");
    assert!(e.user_message().contains("Download it again"));

    // Signed by a key this launcher does not trust.
    let e = prepare(
        &fx.file,
        &fx.root,
        &prepstick_update::test_keys::keys(&[2], &[1]),
        quiet(),
    )
    .unwrap_err();
    assert!(matches!(
        e,
        ApplyError::Update(prepstick_update::UpdateError::UntrustedSignature)
    ));
    // Not wrapped for this launcher's key.
    let e = prepare(
        &fx.file,
        &fx.root,
        &prepstick_update::test_keys::keys(&[1], &[2]),
        quiet(),
    )
    .unwrap_err();
    assert_eq!(e.code(), "not_for_this_launcher");
    // A build without keys.
    let e = prepare(
        &fx.file,
        &fx.root,
        &prepstick_update::Keys::default(),
        quiet(),
    )
    .unwrap_err();
    assert_eq!(e.code(), "no_keys");
    assert_eq!(
        e.user_message(),
        "This Prep Stick build can't read update files."
    );
}

#[test]
fn damaged_chunk_is_found_before_the_stick_is_touched() {
    let fx = fixture();
    let before = stick_files(&fx.root);
    let mut bytes = fs::read(&fx.file).unwrap();
    // Near the end of the body: past the launchers and release.json.
    let at = bytes.len() - 100;
    bytes[at] ^= 0x40;
    fs::write(&fx.file, &bytes).unwrap();
    let e = prepare(&fx.file, &fx.root, &keys(), quiet()).unwrap_err();
    assert_eq!(e.code(), "damaged", "{e}");
    assert_untouched(&fx.root, &before);
    assert!(!fx.root.join(".update").exists());
    assert!(!fx.root.join("backups").exists());
}

#[test]
fn version_rules() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    make_stick(&root, "1.7.0", &old_files());
    // Older: refused.
    let file = build(dir.path(), &Spec::full("1.5.0", new_files()));
    let e = prepare(&file, &root, &keys(), quiet()).unwrap_err();
    assert_eq!(
        e.user_message(),
        "This stick is newer (1.7.0) than this update (1.5.0)."
    );
    // Newer envelope format: the bridge message.
    let mut s = Spec::full("1.8.0", new_files());
    s.tweak = Some(Box::new(|o| o.format_version = 2));
    let file = build(dir.path(), &s);
    let e = prepare(&file, &root, &keys(), quiet()).unwrap_err();
    assert_eq!(e.code(), "needs_newer_launcher");
    assert!(e.user_message().contains("bridge update"));
    // Newer release.json schema: the bridge message too.
    let mut s = Spec::full("1.8.0", new_files());
    s.raw_release = Some(r#"{"schema": 2, "something": "new"}"#.into());
    let file = build(dir.path(), &s);
    let e = prepare(&file, &root, &keys(), quiet()).unwrap_err();
    assert_eq!(e.code(), "needs_newer_launcher");
    // release.json that does not match the header.
    let mut s = Spec::full("1.8.0", new_files());
    s.edit = Some(Box::new(|r| r.version = "9.9.9".into()));
    let file = build(dir.path(), &s);
    assert_eq!(
        prepare(&file, &root, &keys(), quiet()).unwrap_err().code(),
        "damaged"
    );
    // release.json listing a file the body lacks.
    let mut s = Spec::full("1.8.0", new_files());
    s.edit = Some(Box::new(|r| {
        r.components[0].files.push(prepstick_common::ReleaseFile {
            path: "not/there.bin".into(),
            sha256: "a".repeat(64),
            bytes: 3,
        })
    }));
    let file = build(dir.path(), &s);
    assert_eq!(
        prepare(&file, &root, &keys(), quiet()).unwrap_err().code(),
        "damaged"
    );
}

#[test]
fn repair_rewrites_damaged_files_of_the_same_size() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    make_stick(&root, "1.1.0", &new_files());
    let file = build(dir.path(), &Spec::full("1.1.0", new_files()));
    // A bit flips in the model; SHA256SUMS still has the good hash.
    let mut m = fs::read(root.join("models/qwen.gguf")).unwrap();
    m[1000] ^= 1;
    fs::write(root.join("models/qwen.gguf"), &m).unwrap();
    let p = prep(&file, &root);
    assert_eq!(p.mode, Mode::Repair);
    let plan = p.plan(&Choices::default(), &big(&root)).unwrap();
    assert_eq!(
        plan.writes
            .iter()
            .map(|w| w.path.as_str())
            .collect::<Vec<_>>(),
        vec!["models/qwen.gguf"]
    );
    p.run(
        &plan,
        &Choices::default(),
        &big(&root),
        &Hooks::default(),
        quiet(),
    )
    .unwrap();
    assert_eq!(
        fs::read(root.join("models/qwen.gguf")).unwrap(),
        vec![1u8; 300_000]
    );
    assert!(root.join("backups/pre-update-1.1.0-1.1.0").exists());
    assert_sums_ok(&root);
}

#[test]
fn installs_onto_an_empty_volume() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("EMPTY");
    fs::create_dir_all(&root).unwrap();
    let file = build(dir.path(), &new_spec());
    let p = prep(&file, &root);
    assert_eq!(p.mode, Mode::Install);
    let plan = p.plan(&Choices::default(), &big(&root)).unwrap();
    assert_eq!(plan.write_files, new_files().len());
    assert_eq!(plan.backup_bytes, 0);
    let out = p
        .run(
            &plan,
            &Choices::default(),
            &big(&root),
            &Hooks::default(),
            quiet(),
        )
        .unwrap();
    assert!(out.backup.is_none());
    let files = stick_files(&root);
    for x in new_files() {
        assert_eq!(files.get(x.path), Some(&x.data));
    }
    assert!(root.join("data").is_dir());
    assert!(!root.join("backups").exists());
    assert_sums_ok(&root);
    assert_eq!(
        fs::read_to_string(root.join("VERSION")).unwrap(),
        "1.1.0\n2026-12-01\n"
    );
}

/// A volume whose free space before the update is `free`.
fn vol_with_free(root: &Path, free: u64) -> FakeVolume {
    let mut v = FakeVolume::new(root, 64_000_000_000);
    let now = prepstick_apply::Volume::info(&v, root).unwrap().free;
    v.other_used = now - free;
    v
}

#[test]
fn case_1_enough_space() {
    let fx = fixture();
    let p = prep(&fx.file, &fx.root);
    let plan = p.plan(&Choices::default(), &big(&fx.root)).unwrap();
    let v = vol_with_free(&fx.root, plan.need);
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert_eq!(plan.case, SpaceCase::Enough);
    p.run(&plan, &Choices::default(), &v, &Hooks::default(), quiet())
        .unwrap();
    assert_updated(&fx.root);
}

#[test]
fn case_2_replaces_files_one_at_a_time_and_resumes_with_the_file() {
    let fx = fixture();
    let p = prep(&fx.file, &fx.root);
    let need = p.plan(&Choices::default(), &big(&fx.root)).unwrap().need;
    // Just short: fits only once old copies are deleted first.
    let v = vol_with_free(&fx.root, need - 4096);
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert_eq!(plan.case, SpaceCase::AfterDeleting);
    assert!(plan.writes.iter().any(|w| w.in_place));
    // Not without the tick box.
    let e = p
        .run(&plan, &Choices::default(), &v, &Hooks::default(), quiet())
        .unwrap_err();
    assert!(matches!(e, ApplyError::InPlaceNotAgreed));
    assert!(e.user_message().contains("won't start until this finishes"));

    // Pulled after the first file went in place: the journal needs the update file.
    let agree = Choices {
        agree_in_place: true,
        ..Choices::default()
    };
    let e = p
        .run(
            &plan,
            &agree,
            &v,
            &Hooks::fail_at(FailPoint::AfterExtracted(1)),
            quiet(),
        )
        .unwrap_err();
    assert!(matches!(e, ApplyError::Injected(_)));
    let JournalState::NeedsFile(j) = journal::state(&fx.root) else {
        panic!("journal")
    };
    assert!(j.in_place && j.backup.is_some());
    assert!(matches!(
        resume(&fx.root, &Hooks::default(), quiet()),
        Err(ApplyError::NeedsFile)
    ));
    // Started again with the update file: it picks up the journal and finishes, without
    // a second backup.
    let p = prep(&fx.file, &fx.root);
    assert!(p.journal.is_some());
    let plan = p.plan(&Choices::default(), &v).unwrap();
    p.run(&plan, &Choices::default(), &v, &Hooks::default(), quiet())
        .unwrap();
    assert_updated(&fx.root);
    assert_eq!(fs::read_dir(fx.root.join("backups")).unwrap().count(), 1);
}

#[test]
fn case_3_not_enough_until_the_user_makes_room() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    // The stick holds an optional add-on (Full Wikipedia) the user can leave out.
    let mut old = old_files();
    old.push(opt(
        "library/index/wikipedia-full.sqlite",
        vec![7u8; 400_000],
        "wikipedia-full",
    ));
    make_stick(&root, "1.0.0", &old);
    // Files Prep Stick did not put there, and an old backup.
    fs::create_dir_all(root.join("My Files")).unwrap();
    fs::write(root.join("My Files/movie.bin"), vec![0u8; 100_000]).unwrap();
    fs::create_dir_all(root.join("backups/pre-update-0.9.0-1.0.0")).unwrap();
    fs::write(
        root.join("backups/pre-update-0.9.0-1.0.0/app.sqlite"),
        b"old",
    )
    .unwrap();
    let file = build(dir.path(), &new_spec());

    let p = prep(&file, &root);
    let need = p.plan(&Choices::default(), &big(&root)).unwrap().need;
    let v = vol_with_free(&root, need - 300_000);
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert_eq!(plan.case, SpaceCase::NotEnough);
    assert!(plan.missing > 0);
    let e = p
        .run(&plan, &Choices::default(), &v, &Hooks::default(), quiet())
        .unwrap_err();
    assert!(matches!(e, ApplyError::NoRoom { .. }));

    // What takes room.
    let room = p.room();
    assert_eq!(room.other[0].folder, "My Files");
    assert_eq!(room.other[0].bytes, 100_000);
    assert_eq!(room.backups.len(), 1);
    assert!(room.photos_bytes >= 2000);
    assert!(room.update_file_on_stick.is_none());
    let wiki = plan
        .optional
        .iter()
        .find(|o| o.id == "wikipedia-full")
        .unwrap();
    assert!(wiki.on_stick_bytes >= 400_000 && !wiki.left_out);

    // Leaving out Full Wikipedia makes room.
    let choices = Choices {
        leave_out: ["wikipedia-full".to_string()].into(),
        ..Choices::default()
    };
    let plan = p.plan(&choices, &v).unwrap();
    assert_eq!(plan.case, SpaceCase::Enough);
    p.run(&plan, &choices, &v, &Hooks::default(), quiet())
        .unwrap();
    assert!(!root.join("library/index/wikipedia-full.sqlite").exists());
    // The user's own files are never touched.
    assert!(root.join("My Files/movie.bin").exists());
    assert!(root.join("backups/pre-update-0.9.0-1.0.0").exists());
    let r =
        prepstick_common::Release::parse(&fs::read(root.join("release.json")).unwrap()).unwrap();
    assert!(r.component("wikipedia-full").is_none());
    // SHA256SUMS no longer lists it (My Files was never listed).
    let sums = fs::read_to_string(root.join("SHA256SUMS")).unwrap();
    assert!(!sums.contains("wikipedia-full") && !sums.contains("movie.bin"));
}

#[test]
fn optional_add_ons_on_the_stick_are_kept_by_a_full_update() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    let mut old = old_files();
    old.push(opt("maps/region-nc.pmtiles", vec![8u8; 5000], "map-nc"));
    make_stick(&root, "1.0.0", &old);
    let mut s = new_spec();
    s.edit = Some(Box::new(|r| {
        r.addons.push(prepstick_common::release::AddonCompat {
            component: "map-nc".into(),
            versions: vec!["2026-12".into()],
            download: Some("PrepStick-addon-map-nc-2026-12".into()),
            must_replace: false,
        })
    }));
    let file = build(dir.path(), &s);
    let out = apply(
        &file,
        &root,
        &big(&root),
        &Choices::default(),
        &Hooks::default(),
    )
    .unwrap();
    assert!(root.join("maps/region-nc.pmtiles").exists());
    let r =
        prepstick_common::Release::parse(&fs::read(root.join("release.json")).unwrap()).unwrap();
    assert!(r.component("map-nc").is_some());
    assert_sums_ok(&root);
    assert_eq!(out.addons_out_of_date.len(), 1);
    assert_eq!(out.addons_out_of_date[0].component, "map-nc");
    assert!(!out.addons_out_of_date[0].must_replace);
    // At the next start the stick says the same, from its release.json.
    assert_eq!(
        prepstick_apply::stick_addons_out_of_date(&root),
        out.addons_out_of_date
    );
    // A stick with no release.json has nothing to say.
    assert!(prepstick_apply::stick_addons_out_of_date(dir.path()).is_empty());
}

#[test]
fn addon_file_adds_its_component_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    make_stick(&root, "1.1.0", &new_files());
    let mut s = Spec::full(
        "1.1.0",
        vec![opt("maps/region-nc.pmtiles", vec![8u8; 5000], "map-nc")],
    );
    s.kind = Kind::Addon;
    let file = build(dir.path(), &s);
    let p = prep(&file, &root);
    assert_eq!(p.mode, Mode::Addon);
    let version_before = fs::read(root.join("VERSION")).unwrap();
    let plan = p.plan(&Choices::default(), &big(&root)).unwrap();
    p.run(
        &plan,
        &Choices::default(),
        &big(&root),
        &Hooks::default(),
        quiet(),
    )
    .unwrap();
    assert_eq!(fs::read(root.join("VERSION")).unwrap(), version_before);
    let r =
        prepstick_common::Release::parse(&fs::read(root.join("release.json")).unwrap()).unwrap();
    assert!(r.component("map-nc").is_some() && r.component("app").is_some());
    assert_sums_ok(&root);
}

#[test]
fn case_4_release_does_not_fit_this_stick() {
    let fx = fixture();
    let p = prep(&fx.file, &fx.root);
    let v = FakeVolume::new(&fx.root, 999);
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert_eq!(plan.case, SpaceCase::TooSmall);
    let e = p
        .run(&plan, &Choices::default(), &v, &Hooks::default(), quiet())
        .unwrap_err();
    assert!(
        e.user_message()
            .contains("Your stick keeps working as it is.")
    );
}

#[test]
fn backup_that_does_not_fit_can_go_to_the_computer_or_be_skipped() {
    let fx = fixture();
    // A big photo makes the backup the problem.
    fs::write(fx.root.join("data/images/c1/big.jpg"), vec![1u8; 2_000_000]).unwrap();
    let p = prep(&fx.file, &fx.root);
    let skip = Choices {
        backup: BackupChoice::Skip,
        ..Choices::default()
    };
    let need_without = p.plan(&skip, &big(&fx.root)).unwrap().need;
    let v = vol_with_free(&fx.root, need_without + 10_000);
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert_eq!(plan.case, SpaceCase::NotEnough);
    assert!(plan.backup_is_the_problem);
    // Saved to a folder on this computer instead.
    let elsewhere = fx._dir.path().join("Computer backups");
    let to_folder = Choices {
        backup: BackupChoice::Folder(elsewhere.clone()),
        ..Choices::default()
    };
    let plan = p.plan(&to_folder, &v).unwrap();
    assert_eq!(plan.case, SpaceCase::Enough);
    let out = p
        .run(&plan, &to_folder, &v, &Hooks::default(), quiet())
        .unwrap();
    assert!(out.backup.unwrap().starts_with(&elsewhere));
    assert!(!fx.root.join("backups").exists());
    assert_updated(&fx.root);
}

#[test]
fn disk_full_mid_extract_keeps_what_is_staged_and_goes_on() {
    let fx = fixture();
    let before = stick_files(&fx.root);
    let hooks = Hooks {
        disk_full_after: Some(30_000),
        ..Hooks::default()
    };
    let e = apply(
        &fx.file,
        &fx.root,
        &big(&fx.root),
        &Choices::default(),
        &hooks,
    )
    .unwrap_err();
    assert!(matches!(e, ApplyError::OutOfSpace { .. }), "{e}");
    assert!(e.can_retry());
    assert!(e.user_message().contains("What is already done is kept"));
    // Nothing committed; staged files are kept for the next try.
    assert!(matches!(journal::state(&fx.root), JournalState::None));
    assert_untouched(&fx.root, &before);
    let staged = tree(&fx.root.join(".update/staging"));
    assert!(!staged.is_empty());
    // The next plan counts them as done.
    let p = prep(&fx.file, &fx.root);
    let plan = p.plan(&Choices::default(), &big(&fx.root)).unwrap();
    assert!(plan.writes.iter().any(|w| w.staged));
    p.run(
        &plan,
        &Choices::default(),
        &big(&fx.root),
        &Hooks::default(),
        quiet(),
    )
    .unwrap();
    assert_updated(&fx.root);
}

#[test]
fn other_programs_filling_the_stick_mid_update_stop_it_cleanly() {
    let fx = fixture();
    let p = prep(&fx.file, &fx.root);
    let need = p.plan(&Choices::default(), &big(&fx.root)).unwrap().need;
    let mut v = vol_with_free(&fx.root, need);
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert_eq!(plan.case, SpaceCase::Enough);
    // Something else writes to the stick after the plan.
    v.other_used += need;
    let e = p
        .run(&plan, &Choices::default(), &v, &Hooks::default(), quiet())
        .unwrap_err();
    assert!(matches!(e, ApplyError::OutOfSpace { .. }), "{e}");
    assert!(matches!(journal::state(&fx.root), JournalState::None));
}

#[test]
fn fat32_refuses_large_required_files_and_asks_to_leave_out_optional_ones() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    make_stick(&root, "1.0.0", &old_files());
    let mut files = new_files();
    files.push(opt("models/large.gguf", vec![6u8; 400_000], "model-large"));
    let mut s = Spec::full("1.1.0", files);
    s.remove = vec!["models/old.gguf"];
    let file = build(dir.path(), &s);
    let p = prep(&file, &root);
    // FAT32, with its 4 GiB limit scaled down to 350 KB for the test.
    let mut v = big(&root);
    v.fs = FsKind::Fat32;
    v.max_file = Some(350_000);
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert!(plan.fs_blocked_required.is_empty());
    let large = plan
        .optional
        .iter()
        .find(|o| o.id == "model-large")
        .unwrap();
    assert!(large.fs_blocked);
    let e = p
        .run(&plan, &Choices::default(), &v, &Hooks::default(), quiet())
        .unwrap_err();
    assert!(matches!(e, ApplyError::MustLeaveOut { .. }));
    // Leaving it out works.
    let choices = Choices {
        leave_out: ["model-large".to_string()].into(),
        ..Choices::default()
    };
    let plan = p.plan(&choices, &v).unwrap();
    p.run(&plan, &choices, &v, &Hooks::default(), quiet())
        .unwrap();
    assert!(!root.join("models/large.gguf").exists());

    // A required file over the limit stops the update with a reformat note.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    make_stick(&root, "1.0.0", &old_files());
    let file = build(dir.path(), &new_spec());
    let p = prep(&file, &root);
    let mut v = big(&root);
    v.fs = FsKind::Fat32;
    v.max_file = Some(30_000);
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert_eq!(
        plan.fs_blocked_required,
        vec![
            "model-standard".to_string(),
            "library-essentials".to_string()
        ]
    );
    let e = p
        .run(&plan, &Choices::default(), &v, &Hooks::default(), quiet())
        .unwrap_err();
    assert_eq!(e.code(), "filesystem");
    assert!(e.user_message().contains("exFAT"));
    assert!(!root.join(".update").exists());
    // NTFS works, with a note.
    let mut v = big(&root);
    v.fs = FsKind::Ntfs;
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert!(plan.fs_note.unwrap().contains("NTFS"));
}

/// What every disk image test checks on a real exFAT volume mounted at `mount`: the
/// volume numbers, an update, case 3, and a real "disk full" from the OS.
#[allow(dead_code)]
fn on_real_exfat(dir: &Path, mount: &Path) {
    use prepstick_apply::{OsVolume, Volume};
    let small_margin = Choices {
        margin_override: Some(64 * 1024),
        ..Choices::default()
    };
    // exFAT: the real volume numbers, and an update on it.
    let root = mount.join("stick");
    make_stick(&root, "1.0.0", &old_files());
    let info = OsVolume.info(&root).unwrap();
    assert_eq!(info.fs, FsKind::ExFat);
    assert!(info.total > 30_000_000 && info.total < 50_000_000);
    let file = build(dir, &new_spec());
    apply(&file, &root, &OsVolume, &small_margin, &Hooks::default()).unwrap();
    assert_updated(&root);

    // Case 3 for real: a filler leaves too little room.
    let fx_root = mount.join("stick2");
    make_stick(&fx_root, "1.0.0", &old_files());
    let free = OsVolume.info(&fx_root).unwrap().free;
    let filler = mount.join("filler.bin");
    let f = std::fs::File::create(&filler).unwrap();
    f.set_len(free - 200_000).unwrap();
    std::io::Write::write_all(&mut &f, b"x").unwrap();
    drop(f);
    let p = prep(&file, &fx_root);
    let plan = p.plan(&small_margin, &OsVolume).unwrap();
    assert_ne!(plan.case, SpaceCase::Enough, "{plan:?}");

    // A real "disk full" from the OS: almost no room left, and a volume provider that
    // says there is plenty, so the planner and the per-file check let it through.
    let free = OsVolume.info(&fx_root).unwrap().free;
    let f = std::fs::OpenOptions::new()
        .append(true)
        .open(&filler)
        .unwrap();
    f.set_len(std::fs::metadata(&filler).unwrap().len() + free.saturating_sub(8192))
        .unwrap();
    drop(f);
    let before = stick_files(&fx_root);
    let e = apply(
        &file,
        &fx_root,
        &big(&fx_root),
        &small_margin,
        &Hooks::default(),
    )
    .unwrap_err();
    assert!(matches!(e, ApplyError::OutOfSpace { .. }), "{e}");
    assert!(e.can_retry());
    assert!(matches!(journal::state(&fx_root), JournalState::None));
    assert_untouched(&fx_root, &before);
    // Room made: the next try goes on from what is staged and finishes.
    std::fs::remove_file(&filler).unwrap();
    apply(&file, &fx_root, &OsVolume, &small_margin, &Hooks::default()).unwrap();
    assert_updated(&fx_root);
}

/// What every disk image test checks on a real FAT32 volume: detected, with the 4 GiB
/// limit.
#[allow(dead_code)]
fn on_real_fat32(mount: &Path) {
    use prepstick_apply::{OsVolume, Volume};
    let info = OsVolume.info(mount).unwrap();
    assert_eq!(info.fs, FsKind::Fat32);
    assert_eq!(info.max_file, Some(u32::MAX as u64));
}

/// macOS: real exFAT and FAT32 disk images made with `hdiutil`. Run with
/// `cargo test -p prepstick-apply -- --ignored disk_image`.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "makes and mounts disk images with hdiutil"]
fn disk_image_exfat_and_fat32() {
    use std::process::Command;

    struct Mounted {
        dev: String,
        mount: std::path::PathBuf,
    }
    impl Drop for Mounted {
        fn drop(&mut self) {
            let _ = Command::new("hdiutil")
                .args(["detach", &self.dev, "-force"])
                .status();
        }
    }
    fn mount(dir: &Path, fs_name: &str, label: &str, mb: u32) -> Mounted {
        let img = dir.join(format!("{label}.dmg"));
        let ok = Command::new("hdiutil")
            .args([
                "create",
                "-size",
                &format!("{mb}m"),
                "-fs",
                fs_name,
                "-volname",
                label,
            ])
            .arg(&img)
            .status()
            .unwrap()
            .success();
        assert!(ok, "hdiutil create");
        let out = Command::new("hdiutil")
            .args(["attach", "-nobrowse", "-plist"])
            .arg(&img)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let mount = text
            .split("<key>mount-point</key>")
            .nth(1)
            .and_then(|s| s.split("<string>").nth(1))
            .and_then(|s| s.split("</string>").next())
            .expect("mount point")
            .to_string();
        let dev = text
            .split("<key>dev-entry</key>")
            .nth(1)
            .and_then(|s| s.split("<string>").nth(1))
            .and_then(|s| s.split("</string>").next())
            .expect("dev entry")
            .to_string();
        Mounted {
            dev,
            mount: mount.into(),
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let m = mount(dir.path(), "ExFAT", "PSEXFAT", 40);
    on_real_exfat(dir.path(), &m.mount);
    drop(m);
    let m = mount(dir.path(), "MS-DOS FAT32", "PSFAT", 40);
    on_real_fat32(&m.mount);
}

/// Linux: real exFAT and FAT32 images on loop devices. Needs `sudo` without a password
/// prompt (`losetup`, `mount`), `mkfs.exfat` (exfatprogs) and `mkfs.vfat` (dosfstools).
/// Run with `cargo test -p prepstick-apply -- --ignored disk_image`.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "makes loop devices and mounts them with sudo"]
fn disk_image_exfat_and_fat32_linux() {
    use std::process::Command;

    fn run(cmd: &mut Command) -> String {
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{cmd:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
    struct Mounted {
        dev: String,
        mount: std::path::PathBuf,
    }
    impl Drop for Mounted {
        fn drop(&mut self) {
            let _ = Command::new("sudo")
                .args(["-n", "umount"])
                .arg(&self.mount)
                .status();
            let _ = Command::new("sudo")
                .args(["-n", "losetup", "-d", &self.dev])
                .status();
        }
    }
    fn mount(dir: &Path, mkfs: &[&str], label: &str, mb: u64) -> Mounted {
        let img = dir.join(format!("{label}.img"));
        std::fs::File::create(&img)
            .unwrap()
            .set_len(mb * 1024 * 1024)
            .unwrap();
        run(Command::new(mkfs[0]).args(&mkfs[1..]).arg(&img));
        let dev = run(Command::new("sudo")
            .args(["-n", "losetup", "--find", "--show"])
            .arg(&img));
        let mount = dir.join(label);
        std::fs::create_dir_all(&mount).unwrap();
        let (uid, gid) = (
            run(Command::new("id").arg("-u")),
            run(Command::new("id").arg("-g")),
        );
        run(Command::new("sudo")
            .args(["-n", "mount", "-o", &format!("uid={uid},gid={gid}"), &dev])
            .arg(&mount));
        Mounted { dev, mount }
    }

    let dir = tempfile::tempdir().unwrap();
    let m = mount(dir.path(), &["mkfs.exfat", "-L", "PSEXFAT"], "psexfat", 40);
    on_real_exfat(dir.path(), &m.mount);
    drop(m);
    let m = mount(
        dir.path(),
        &["mkfs.vfat", "-F", "32", "-n", "PSFAT"],
        "psfat",
        64,
    );
    on_real_fat32(&m.mount);
}

/// Windows: real exFAT and FAT32 VHDs made and attached with `diskpart`. Run from an
/// administrator prompt with `cargo test -p prepstick-apply -- --ignored disk_image`.
#[cfg(windows)]
#[test]
#[ignore = "makes and attaches VHDs with diskpart (administrator)"]
fn disk_image_exfat_and_fat32_vhd() {
    use std::process::Command;

    fn diskpart(dir: &Path, script: &str) {
        let f = dir.join("diskpart.txt");
        std::fs::write(&f, script).unwrap();
        let out = Command::new("diskpart").arg("/s").arg(&f).output().unwrap();
        assert!(
            out.status.success(),
            "diskpart: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
    struct Mounted {
        dir: std::path::PathBuf,
        vhd: std::path::PathBuf,
        mount: std::path::PathBuf,
    }
    impl Drop for Mounted {
        fn drop(&mut self) {
            let f = self.dir.join("detach.txt");
            let script = format!(
                "select vdisk file=\"{}\"\ndetach vdisk\n",
                self.vhd.display()
            );
            if std::fs::write(&f, script).is_ok() {
                let _ = Command::new("diskpart").arg("/s").arg(&f).status();
            }
        }
    }
    fn mount(dir: &Path, fs: &str, label: &str, mb: u32) -> Mounted {
        let letter = ('G'..='Z')
            .rev()
            .find(|l| !Path::new(&format!("{l}:\\")).exists())
            .expect("a free drive letter");
        let vhd = dir.join(format!("{label}.vhd"));
        diskpart(
            dir,
            &format!(
                "create vdisk file=\"{}\" maximum={mb} type=fixed\n\
                 select vdisk file=\"{}\"\n\
                 attach vdisk\n\
                 create partition primary\n\
                 format fs={fs} label={label} quick\n\
                 assign letter={letter}\n",
                vhd.display(),
                vhd.display()
            ),
        );
        Mounted {
            dir: dir.to_path_buf(),
            vhd,
            mount: format!("{letter}:\\").into(),
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let m = mount(dir.path(), "exfat", "PSEXFAT", 40);
    on_real_exfat(dir.path(), &m.mount);
    drop(m);
    let m = mount(dir.path(), "fat32", "PSFAT", 64);
    on_real_fat32(&m.mount);
}

#[test]
fn io_error_mid_commit_is_finished_by_the_next_run() {
    for i in 0..64 {
        let fx = fixture();
        let p = prep(&fx.file, &fx.root);
        let plan = p.plan(&Choices::default(), &big(&fx.root)).unwrap();
        let hooks = Hooks {
            io_error_at: Some(FailPoint::BeforeStep(i)),
            ..Hooks::default()
        };
        match p.run(&plan, &Choices::default(), &big(&fx.root), &hooks, quiet()) {
            Ok(_) => {
                assert!(i >= 9, "every commit step was tried");
                return;
            }
            Err(e) => {
                assert!(matches!(e, ApplyError::Io(_)), "{e}");
                assert!(e.can_retry());
            }
        }
        // Update again on the same screen: the same Prepared and plan finish the commit.
        let out = p
            .run(
                &plan,
                &Choices::default(),
                &big(&fx.root),
                &Hooks::default(),
                quiet(),
            )
            .unwrap();
        assert_eq!(out.version, "1.1.0");
        assert_eq!(
            out.backup.as_deref(),
            Some(fx.root.join("backups/pre-update-1.0.0-1.1.0").as_path())
        );
        assert_updated(&fx.root);
        assert_eq!(fs::read_dir(fx.root.join("backups")).unwrap().count(), 1);
    }
    panic!("never got past the commit");
}

#[test]
fn another_files_unfinished_update_is_refused() {
    let fx = fixture();
    let p = prep(&fx.file, &fx.root);
    let plan = p.plan(&Choices::default(), &big(&fx.root)).unwrap();
    let e = p
        .run(
            &plan,
            &Choices::default(),
            &big(&fx.root),
            &Hooks::fail_at(FailPoint::BeforeStep(1)),
            quiet(),
        )
        .unwrap_err();
    assert!(matches!(e, ApplyError::Injected(_)));
    let mut j = journal::read(&fx.root).unwrap().unwrap();
    j.body_sha256 = "0".repeat(64);
    journal::write(&fx.root, &j).unwrap();
    let e = p
        .run(
            &plan,
            &Choices::default(),
            &big(&fx.root),
            &Hooks::default(),
            quiet(),
        )
        .unwrap_err();
    assert!(matches!(e, ApplyError::Damaged(_)), "{e}");
}

#[test]
fn disk_full_mid_extract_makes_one_backup() {
    let fx = fixture();
    let hooks = Hooks {
        disk_full_after: Some(30_000),
        ..Hooks::default()
    };
    let p = prep(&fx.file, &fx.root);
    let plan = p.plan(&Choices::default(), &big(&fx.root)).unwrap();
    assert!(plan.backup_bytes > 0);
    let e = p
        .run(&plan, &Choices::default(), &big(&fx.root), &hooks, quiet())
        .unwrap_err();
    assert!(matches!(e, ApplyError::OutOfSpace { .. }), "{e}");
    // The next plan needs no room for a second backup, on the same Prepared or a new one.
    assert_eq!(
        p.backup_made(),
        Some(fx.root.join("backups/pre-update-1.0.0-1.1.0"))
    );
    let again = prep(&fx.file, &fx.root);
    let plan = again.plan(&Choices::default(), &big(&fx.root)).unwrap();
    assert_eq!(plan.backup_bytes, 0);
    let out = again
        .run(
            &plan,
            &Choices::default(),
            &big(&fx.root),
            &Hooks::default(),
            quiet(),
        )
        .unwrap();
    assert_updated(&fx.root);
    let backups: Vec<_> = fs::read_dir(fx.root.join("backups"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(backups, vec!["pre-update-1.0.0-1.1.0"]);
    assert_eq!(
        out.backup.unwrap(),
        fx.root.join("backups/pre-update-1.0.0-1.1.0")
    );
    // The record went with .update/.
    assert!(!fx.root.join(prepstick_apply::backup::MADE_FILE).exists());
}

#[test]
fn kept_add_on_whose_file_the_release_removes_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("stick");
    let mut old = old_files();
    old.push(opt("maps/region-nc.pmtiles", vec![8u8; 5000], "map-nc"));
    old.push(opt("maps/region-nc.gazetteer", vec![9u8; 500], "map-nc"));
    old.push(opt("maps/region-sc.pmtiles", vec![7u8; 500], "map-sc"));
    make_stick(&root, "1.0.0", &old);
    let mut s = new_spec();
    // map-nc loses one file; map-sc loses its only file.
    s.remove = vec![
        "models/old.gguf",
        "maps/region-nc.gazetteer",
        "maps/region-sc.pmtiles",
    ];
    let file = build(dir.path(), &s);
    apply(
        &file,
        &root,
        &big(&root),
        &Choices::default(),
        &Hooks::default(),
    )
    .unwrap();
    assert!(root.join("maps/region-nc.pmtiles").exists());
    assert!(!root.join("maps/region-nc.gazetteer").exists());
    assert!(!root.join("maps/region-sc.pmtiles").exists());
    let r =
        prepstick_common::Release::parse(&fs::read(root.join("release.json")).unwrap()).unwrap();
    let nc = r.component("map-nc").unwrap();
    assert_eq!(nc.files.len(), 1);
    assert!(r.component("map-sc").is_none());
    assert_sums_ok(&root);
}

/// An add-on on the stick whose file a required component of the new release now lists
/// (the pack folded into the library): kept, its path is listed once; left out, the
/// file is not deleted, as the release's copy is the same and never written.
#[test]
fn add_on_folded_into_a_required_component() {
    for leave_out in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("stick");
        let books = vec![6u8; 3000];
        let mut old = old_files();
        old.push(opt(
            "library/index/self-reliance.sqlite",
            books.clone(),
            "pack-self-reliance",
        ));
        old.push(opt(
            "library/LICENSES-self-reliance.md",
            "books",
            "pack-self-reliance",
        ));
        make_stick(&root, "1.0.0", &old);
        let mut new = new_files();
        new.push(f(
            "library/index/self-reliance.sqlite",
            books.clone(),
            "library-essentials",
        ));
        let mut s = Spec::full("1.1.0", new);
        s.remove = vec!["models/old.gguf"];
        let file = build(dir.path(), &s);
        let mut choices = Choices::default();
        if leave_out {
            choices.leave_out.insert("pack-self-reliance".into());
        }
        apply(&file, &root, &big(&root), &choices, &Hooks::default()).unwrap();
        assert_eq!(
            fs::read(root.join("library/index/self-reliance.sqlite")).unwrap(),
            books,
            "leave_out {leave_out}"
        );
        let r = prepstick_common::Release::parse(&fs::read(root.join("release.json")).unwrap())
            .unwrap();
        let ess = r.component("library-essentials").unwrap();
        assert!(
            ess.files
                .iter()
                .any(|f| f.path == "library/index/self-reliance.sqlite")
        );
        match r.component("pack-self-reliance") {
            Some(c) => {
                assert!(!leave_out);
                assert_eq!(
                    c.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
                    ["library/LICENSES-self-reliance.md"]
                );
            }
            None => {
                assert!(leave_out);
                assert!(!root.join("library/LICENSES-self-reliance.md").exists());
            }
        }
        assert_sums_ok(&root);
    }
}

#[test]
fn unused_staged_files_count_as_free_room() {
    let fx = fixture();
    let p = prep(&fx.file, &fx.root);
    let need = p.plan(&Choices::default(), &big(&fx.root)).unwrap().need;
    // 1 MB staged by an attempt with another file.
    let stale = fx.root.join(".update/staging/models/other.gguf");
    fs::create_dir_all(stale.parent().unwrap()).unwrap();
    fs::write(&stale, vec![0u8; 1_000_000]).unwrap();
    let v = vol_with_free(&fx.root, need.saturating_sub(500_000));
    let plan = p.plan(&Choices::default(), &v).unwrap();
    assert_eq!(plan.case, SpaceCase::Enough, "{plan:?}");
    p.run(&plan, &Choices::default(), &v, &Hooks::default(), quiet())
        .unwrap();
    assert_updated(&fx.root);
}
