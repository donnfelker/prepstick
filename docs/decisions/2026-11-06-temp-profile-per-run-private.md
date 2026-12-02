# Temporary profile is a fresh private folder per run

- Date: 2026-11-06
- Status: accepted
- Supersedes: `2026-11-05-launcher-temp-profile.md` (the folder location only; the 20 MiB and 200 MiB thresholds are unchanged)

## Decision

When the stick's `data/` is read-only or full, the launcher creates `<OS temp>/prepstick-profile-<24 random hex>/` with `create_dir` (it fails if the name exists, and never follows a symlink there), mode 0700 on Unix, retrying with a new name on a collision. It sets the process umask to 077 first, so SQLite, its WAL, logs, and the copied `settings.json` are 0600. Settings are copied with `create_new` and mode 0600. If no folder can be made, the stick's folder is used with the warning and the write errors show up as they happen.

## Why

The fixed `<temp>/prepstick-temp-profile` path with default permissions let other users on a shared Linux `/tmp` read chats, or create the folder or a symlink there first and capture or redirect the writes. A random name made fresh each run, owner-only, closes both.

What is given up: a second run on the same read-only stick no longer finds the previous session's temp chats (the warning already says this session's chats are not on the stick), and two launches on a read-only stick are no longer caught by the single-instance lock, since each gets its own folder.

## Follow-up

Old temp profiles are left for the OS to clean, as before.
