# macOS app runs without a Dock icon

- Date: 2026-11-05
- Status: accepted

## Decision

`Prep Stick.app` sets `LSUIElement` to true. The bundle is `Contents/MacOS/prepstick` (the launcher) with the engine in `Contents/MacOS/engine-metal/`; non-code files such as the engine LICENSE go in `Contents/Resources/engine/`. Minimum macOS is 13.3.

## Why

The launcher has no native window; the UI is in the browser and has a Quit button. Without `LSUIElement`, macOS shows a Dock icon for an app that never answers Dock events. `codesign` refuses to sign a bundle with non-code files in `Contents/MacOS` (verified: "code object is not signed at all, In subcomponent: .../LICENSE"), so the LICENSE moved to Resources. 13.3 is the `minos` of the llama.cpp macOS build.
