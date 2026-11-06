# Bundle OpenSSL 3 libraries with the Linux engine

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05)

## Decision

Ship `libssl.so.3` and `libcrypto.so.3` (OpenSSL 3.0.2, Ubuntu 22.04 `libssl3` 3.0.2-0ubuntu1.30, Apache 2.0) in each `bin/linux-x64/engine-*` folder next to `libgomp.so.1`. `scripts/fetch-engine.sh --linux-lib FILE` places them; `release.yml` takes them from an `ubuntu:22.04` container. The notice is `licenses/OpenSSL-3-Apache-2.0.txt`.

## Why

In a bare `debian:12` container the engine exited with status 127 (`libssl.so.3: cannot open shared object file`) and the launcher never reached Ready. With the bundled copies (found through `RUNPATH=$ORIGIN`), `start-linux.sh` reached Ready on Ubuntu 22.04, Ubuntu 24.04, Debian 12, and Fedora 41 containers with the stick mounted noexec. Most desktop installs already have OpenSSL 3, but the stick cannot depend on that.

This ships TLS code inside the engine folder. The app still makes no network connections: the engine runs with `--offline` and is never given a download flag, and the Rust side stays TLS-free (`deny.toml`). The alternative from `2026-11-05-linux-engine-libgomp.md`, building llama.cpp ourselves with OpenSSL off, removes the libraries entirely and is still the better long-term answer.

## Follow-up

Lead decision: accept this for v1, or build our own Linux engine (OpenSSL off, older glibc) before Gate 2. If we build our own, drop the two libraries and this notice.
- Accepted for v1. Build our own Linux engine with `LLAMA_CURL=OFF` (no OpenSSL, no network code) before launch.
