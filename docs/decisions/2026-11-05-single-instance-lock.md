# One Prep Stick per stick, second launch opens the first

- Date: 2026-11-05
- Status: accepted

## Decision

The launcher takes an OS file lock on `data/prepstick.lock` (`File::try_lock`) before doing anything else. While it runs it writes its browser URL to `data/session.url` (mode 0600 on Unix, removed on exit). A second launch on the same data folder finds the lock held, waits up to 15 s for that URL, opens it in the browser (or prints it with `--no-browser`), and exits. If the filesystem cannot lock, the launcher logs a warning and runs without the check.

## Why

The eval agent found that two launchers on one stick kill each other's engine: the second treats `data/engine.pid` as stale and kills it. Users double-click twice when a launch looks slow, so this is a real case. Opening the running copy is what they meant to do.

## Follow-up

- Confirm `try_lock` works on exFAT on Windows, macOS, and Linux during the Gate 2 hardware tests. If it fails there, the app falls back to running without the check, which brings the bug back.
- The session URL (with its token) sits on the stick while the app runs. It is per-session and only works on 127.0.0.1, so the exposure is small.
