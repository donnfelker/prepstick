# Settings stored in data/settings.json

- Date: 2026-11-05
- Status: accepted

## Decision

User settings live in `data/settings.json` with atomic writes (temp file then rename), not in SQLite.

## Why

The launcher reads settings before the app server starts, to pick the model.
