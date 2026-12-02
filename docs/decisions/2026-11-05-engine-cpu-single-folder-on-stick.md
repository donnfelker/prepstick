# Stick images carry engine-cpu/ only

- Date: 2026-11-05
- Status: accepted (implements 2026-11-05-single-cpu-engine-folder.md)

## Decision

`scripts/fetch-engine.sh` now writes the Windows and Linux CPU builds to `engine-cpu/` only, not to both `engine-cpu-avx2/` and `engine-cpu-baseline/`. The launcher already accepts `engine-cpu/` for both CPU backends (`SHARED_CPU_FOLDER` in `crates/launcher/src/backend.rs`), so the interim double copy in the accepted record is no longer needed.

## Why

It saves about 45 MB per OS. Verified on Linux containers: the launcher picked `engine-cpu/llama-server` with backend `cpu-avx2`.
