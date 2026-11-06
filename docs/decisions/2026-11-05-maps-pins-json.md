# Pins and "I'm here" in data/pins.json

- Date: 2026-11-05
- Status: accepted

## Decision

Pins live in `DataPaths::pins()` (`data/pins.json`): `{ "version": 1, "pins": [ { "id", "name", "note", "lat", "lon", "created_at", "updated_at" } ], "here": { "lat", "lon", "set_at" } | null }`. Every change writes a temp file in the same folder, syncs it, and renames it over the old file. A damaged file is an error, never silently replaced. One writer at a time (a server-wide async lock). Limits: 5,000 pins, names 200 characters, notes 2,000. "I'm here" is set by tapping the map; there is no GPS.

## Why

One small JSON file matches the existing settings file and keeps stick writes small and atomic. Keeping "here" in the same file makes it one read for `find_place`.
