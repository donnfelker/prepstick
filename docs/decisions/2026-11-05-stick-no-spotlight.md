# Stick images ask macOS not to index or log file events

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05)

## Decision

`make-stick.sh` writes two empty marker files at the stick root: `.metadata_never_index` (Spotlight skips the volume) and `.fseventsd/no_log` (macOS keeps no file-event log on it).

## Why

Without them, every Mac the stick is plugged into indexes several GB of models and library files and writes the index and event logs to the stick. That is slow on a USB stick and goes against keeping writes to the stick small. Both files are hidden and ignored by Windows and Linux.
