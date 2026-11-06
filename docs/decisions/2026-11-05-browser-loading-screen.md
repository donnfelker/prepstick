# Load progress in the browser, not a native splash

- Date: 2026-11-05
- Status: accepted

## Decision

The launcher opens the browser right away; the app server serves a loading screen with engine progress. A tray icon stays optional.

## Why

One UI to build and test on three OSes and no GUI toolkit in the launcher. The plan item asked for a native splash or tray icon.
