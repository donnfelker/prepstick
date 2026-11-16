//! Runs the `prepstick` binary: the `--apply` placeholder and the journal check.

use std::process::Command;
use std::time::Duration;

fn prepstick() -> Command {
    Command::new(env!("CARGO_BIN_EXE_prepstick"))
}

#[test]
fn apply_is_not_built_yet() {
    let out = prepstick()
        .args(["--apply", "/nowhere/PrepStick-1.1.0.prepstick-update"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("Applying updates is not built yet (U2)"),
        "{err}"
    );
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
    // The single-instance lock was never taken.
    assert!(!stick.join("data/prepstick.lock").exists());
}
