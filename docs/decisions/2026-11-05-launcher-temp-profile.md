# Temporary profile when the stick cannot be written

- Date: 2026-11-05
- Status: superseded by 2026-11-06-temp-profile-per-run-private.md

## Decision

At start the launcher writes and removes a small file in `data/` and reads free space on that disk. If the write fails or less than 20 MiB is free, it uses `<OS temp>/prepstick-temp-profile/` as the data folder, copies `settings.json` there if the temp folder has none, and sets `AppConfig.profile_warning`. Under 200 MiB free it only logs a warning.

## Why

20 MiB is enough for SQLite and logs for one session; below that writes start failing. A fixed temp folder name means a second run on the same read-only stick keeps that session's chats until the OS clears its temp folder.
