# USB layout with one folder per engine build

- Date: 2026-11-05
- Status: accepted

## Decision

Adopt the USB layout proposed in the plan. Each engine build sits in its own folder: `bin/<platform>/engine-<backend>/llama-server[.exe]` plus its shared libraries. macOS uses `bin/macos/` in dev and `Prep Stick.app/Contents/MacOS/engine-metal/` on the stick.

## Why

The spec's layout block was empty. llama.cpp builds ship DLLs and dylibs beside the server; separate folders keep backends from overwriting each other.
