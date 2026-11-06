# Windows launcher links the C runtime statically

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05)

## Decision

`.cargo/config.toml` sets `-C target-feature=+crt-static` for `x86_64-pc-windows-msvc`. `Start Prep Stick.exe` then imports only Windows system DLLs (no `VCRUNTIME140.dll`, no `api-ms-win-crt-*`). The engine folders still get app-local VC++ runtime DLLs (`2026-11-05-windows-vcruntime-app-local.md`), because the llama.cpp builds link the runtime dynamically.

## Why

The first cross-built `prepstick.exe` imported `VCRUNTIME140.dll`. It sits alone at the stick root, so on a clean Windows machine without the redistributable it would fail before it could show any message. Copying the DLLs to the root as well would clutter the folder users see. Static CRT is the standard Rust answer and costs about 120 KB. Verified by `llvm-objdump -p` on the cargo-xwin build; `release.yml` checks it again with `dumpbin /dependents`.

## Follow-up

`RUSTFLAGS` in the environment replaces config `rustflags`, so release builds must not set it (`release.yml` says so). `ci.yml` sets `RUSTFLAGS=-D warnings`, so its Windows test build uses the dynamic CRT; that is fine for tests.
