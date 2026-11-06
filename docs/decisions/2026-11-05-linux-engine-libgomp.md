# Bundle libgomp with the Linux engine; consider our own Linux build

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05, so Phase 2 packaging can proceed)

## Decision

Ship `libgomp.so.1` (GCC OpenMP runtime, from Ubuntu 22.04 `libgomp1` 12.3.0) inside each Linux engine folder, with its license in `licenses/libgomp-GCC-RUNTIME-LICENSE.txt` (GPL 3 with the GCC Runtime Library Exception, which allows this). `scripts/fetch-engine.sh --libgomp FILE` places it.

## Why

The official Linux archives link `libgomp.so.1`, which minimal Ubuntu 22.04, Ubuntu 24.04, and Debian 12 installs lack. With the bundled copy next to `llama-server`, `RUNPATH=$ORIGIN` finds it and the server ran in a bare Ubuntu 24.04 container.

## Follow-up

The official Linux build also needs the host's OpenSSL 3 (`libssl.so.3`) and glibc 2.34 / GLIBCXX_3.4.30 (Ubuntu 22.04, Debian 12, Fedora 36 or newer). Building llama.cpp ourselves for Linux, with OpenSSL off and on an older glibc, would remove those limits and drop TLS code from the engine. Decide before Phase 2's Linux test machines.
