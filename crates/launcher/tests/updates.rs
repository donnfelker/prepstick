//! Runs the `prepstick` binary: `--apply` refusals and the journal check.

use std::process::Command;
use std::time::Duration;

fn prepstick() -> Command {
    Command::new(env!("CARGO_BIN_EXE_prepstick"))
}

fn fake_stick(dir: &std::path::Path) {
    std::fs::create_dir_all(dir.join("models")).unwrap();
    std::fs::write(dir.join("models/manifest.json"), "{}").unwrap();
    std::fs::write(dir.join("VERSION"), "1.0.0\n2026-11-15\n").unwrap();
}

#[test]
fn apply_refuses_a_file_that_is_not_an_update() {
    let dir = tempfile::tempdir().unwrap();
    fake_stick(dir.path());
    let file = dir.path().join("PrepStick-1.1.0.prepstick-update");
    std::fs::write(&file, b"not an update").unwrap();
    let out = prepstick()
        .arg("--apply")
        .arg(&file)
        .arg("--stick-root")
        .arg(dir.path())
        .arg("--yes")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("Download it again"), "{err}");
}

#[test]
fn apply_in_a_build_without_keys_says_so() {
    use prepstick_update::builder::{BuildOptions, build_update};
    use prepstick_update::test_keys;
    let dir = tempfile::tempdir().unwrap();
    let stick = dir.path().join("stick");
    fake_stick(&stick);
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("README.txt"), "hi").unwrap();
    let mut o = BuildOptions::new("1.1.0");
    o.signing = vec![(test_keys::signing_id(1), test_keys::signing(1))];
    o.recipients = vec![(test_keys::launcher_id(1), test_keys::launcher(1))];
    let file = dir.path().join("PrepStick-1.1.0.prepstick-update");
    build_update(&src, &o, &file).unwrap();
    let out = prepstick()
        .arg("--apply")
        .arg(&file)
        .arg("--stick-root")
        .arg(&stick)
        .arg("--yes")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("This Prep Stick build can't read update files."),
        "{err}"
    );
    // Nothing on the stick changed.
    assert!(!stick.join(".update").exists());
    assert!(!stick.join("backups").exists());
}

#[test]
fn unfinished_update_blocks_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let stick = dir.path();
    std::fs::create_dir_all(stick.join("models")).unwrap();
    std::fs::write(stick.join("models/manifest.json"), "{}").unwrap();
    std::fs::create_dir_all(stick.join(".update")).unwrap();
    std::fs::write(stick.join(".update/journal.json"), "{}").unwrap();
    let mut child = prepstick()
        .arg("--stick-root")
        .arg(stick)
        .arg("--no-browser")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // It must stop on its own, without starting the app server.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            panic!("prepstick kept running with an unfinished update");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("An update did not finish. Run it again to finish it."),
        "{err}"
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!stdout.contains("Open Prep Stick at"), "{stdout}");
}

/// One HTTP/1.1 GET on loopback with the screen's token; returns the body.
fn get_state(base: &str, token: &str) -> Option<String> {
    use std::io::{Read, Write};
    let host = base.trim_start_matches("http://");
    let mut s = std::net::TcpStream::connect(host).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    write!(
        s,
        "GET /api/state HTTP/1.1\r\nHost: {host}\r\nx-prepstick-token: {token}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    out.split_once("\r\n\r\n").map(|(_, b)| b.to_string())
}

/// The real hand-off: the frozen reader copies the launcher out of the update file and
/// runs it with only `--apply <file> --stick-root <root>`. The launcher in the file is
/// this build's `prepstick`, which holds no keys (build.rs refuses test keys), so it gets
/// as far as its Update screen and says it can't read update files.
#[test]
fn hand_off_runs_the_launcher_from_the_file() {
    use prepstick_update::builder::{BuildOptions, LauncherSource, build_update};
    use prepstick_update::test_keys;
    let dir = tempfile::tempdir().unwrap();
    let stick = dir.path().join("stick");
    fake_stick(&stick);
    let src = dir.path().join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("README.txt"), "hi").unwrap();
    let mut o = BuildOptions::new("1.1.0");
    o.launchers = vec![LauncherSource {
        platform: prepstick_update::this_platform(),
        name: "prepstick".into(),
        source: env!("CARGO_BIN_EXE_prepstick").into(),
    }];
    o.signing = vec![(test_keys::signing_id(1), test_keys::signing(1))];
    o.recipients = vec![(test_keys::launcher_id(1), test_keys::launcher(1))];
    let file = dir.path().join("PrepStick-1.1.0.prepstick-update");
    build_update(&src, &o, &file).unwrap();

    let temp = dir.path().join("tmp");
    std::fs::create_dir_all(&temp).unwrap();
    let h = prepstick_update::hand_off(
        &file,
        &stick,
        &test_keys::keys(&[1], &[1]),
        &prepstick_update::this_platform(),
        &temp,
    )
    .unwrap();
    assert_eq!(
        std::fs::read(&h.program).unwrap(),
        std::fs::read(env!("CARGO_BIN_EXE_prepstick")).unwrap()
    );
    let url_file = dir.path().join("screen.url");
    let mut child = h
        .command()
        .env("PREPSTICK_UPDATE_URL_FILE", &url_file)
        .env("PREPSTICK_UPDATE_CONFIRMED", "1")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut seen = None;
    while std::time::Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("the new launcher stopped early ({status})");
        }
        if let Ok(url) = std::fs::read_to_string(&url_file)
            && let Some((base, token)) = url.trim().split_once("/?t=")
            && let Some(body) = get_state(base, token)
            && body.contains("\"phase\":\"failed\"")
        {
            seen = Some(body);
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    let body = seen.expect("the new launcher's Update screen");
    assert!(body.contains("\"screen\":\"apply\""), "{body}");
    assert!(
        body.contains("This Prep Stick build can't read update files."),
        "{body}"
    );
    // Nothing on the stick changed.
    assert!(!stick.join(".update").exists());
    assert!(!stick.join("backups").exists());
    let _ = std::fs::remove_dir_all(&h.temp_dir);
}
