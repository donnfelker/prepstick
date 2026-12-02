# One CPU engine folder per OS instead of CPU-AVX2 and CPU-baseline

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05, so Phase 2 packaging can proceed)

## Decision

Ship one CPU engine build per OS (Windows x64, Linux x64). It contains every `ggml-cpu-<microarch>` library from the llama.cpp release (14 variants, from `x64` and `sse42` up to `zen4` and `sapphirerapids`), and ggml loads the best one for the host at startup. Until `EngineBackend` in `crates/common` gets a single CPU entry, `scripts/fetch-engine.sh` copies that same build into both `engine-cpu-avx2/` and `engine-cpu-baseline/` so the current launcher finds it either way.

## Why

The b12110 Windows and Linux CPU archives are built with dynamic backend loading. In an amd64 Ubuntu container with AVX2, the server logged `loaded CPU backend from /e/libggml-cpu-haswell.so`. Two folders with identical files cost about 45 MB per OS for nothing, and the launcher's AVX2 detection becomes unneeded for engine choice. The alternative, building separate AVX2 and baseline binaries ourselves, adds build work and gains nothing.

## Follow-up

- Contract change for the lead: collapse `CpuAvx2` and `CpuBaseline` into one `Cpu` backend with slug `cpu` (or keep both slugs mapped to the same folder).
- Confirm the variant choice on a real non-AVX2 machine and on the baseline laptop.
