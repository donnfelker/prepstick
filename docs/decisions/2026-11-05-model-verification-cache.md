# Model check cache and local copy

- Date: 2026-11-05
- Status: accepted

## Decision

- `data/verified.json` maps file name to `{size, mtime_ns, sha256}`. A model whose size and mtime match an entry with the manifest's hash is not hashed again. A size that differs from the manifest fails at once without hashing.
- On failure the engine state is `Failed` with a message naming the file and the manifest's `repair_url`. The URL is never fetched.
- The optional local copy (`Settings.cache_model_locally`) goes to the OS local app-data folder for "Prep Stick" (`directories` crate) under `models/`, copied through a `.partial` file and renamed. It has its own `verified.json` there. If there is not room for the model plus 1 GiB, or the copy fails its check, the launcher runs from the stick.

## Why

Hashing a 2.7 GB model takes many seconds from a USB stick; doing it only when the file changes keeps later starts fast. A separate cache file for the local copy keeps two files with the same name and different mtimes from overwriting each other's entries.
