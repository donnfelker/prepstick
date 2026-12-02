# Phase 1 spike results

**Gate 1 is NOT passed.** Every number here comes from a 2023 M3 Max MacBook Pro (128 GB, Metal GPU) reading the model from its internal SSD. That machine is far above the baseline, and no USB stick was used. Gate 1 needs the baseline laptop (2020-era Intel i5, 8 GB RAM, no GPU) reading from a real exFAT stick. The waiver that lets Phase 2 code go ahead is in `docs/decisions/2026-11-05-gate-1-waived-for-software.md`; this run does not change it.

## Gate 1 criteria

On the 8 GB, no-GPU, 2020-era i5 baseline laptop, with the model on a real exFAT stick:

| Criterion | Target | Status |
|---|---|---|
| Qwen3.5 4B Q4_K_M generation speed | 8+ tok/s | not measured on baseline |
| Load time from the stick (start to `/health` 200) | under 30 s | not measured on baseline |
| Plug-in to first answer (plan goal, not a gate) | under 60 s | not measured |

Run on the baseline: `scripts/spike/bench.ps1 -StickRoot E:\` (Windows) or `scripts/spike/bench.sh /media/$USER/PREPSTICK` (Linux), then paste the table row below. Use a freshly plugged stick so the load is cold.

## Engine and model

| Item | Value |
|---|---|
| Engine | llama.cpp b12110 (commit `cd959bae9`, ggml 0.29.0), official macOS arm64 release archive |
| Model | `Qwen3.5-4B-Q4_K_M.gguf` from `unsloth/Qwen3.5-4B-GGUF` (Qwen does not publish a GGUF for this model) |
| Model license | Apache 2.0 (model card `license: apache-2.0`, LICENSE file in `Qwen/Qwen3.5-4B`) |
| Size | 2,740,937,888 bytes (2.55 GiB) |
| SHA-256 | `00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4` (matches the Hugging Face LFS hash) |
| Context used | 16,384 tokens (512 MiB KV; total engine memory about 3.8 GiB on Metal) |
| Flags | as in `docs/engine.md` (`--reasoning off`, `--parallel 1`, `--cache-ram 0`, ...) |

The model name in the plan (Qwen3.5 4B) exists as named. No substitute was needed.

## Results so far

Columns match the harness output. "Read" is a sequential read of the model file. "Load" is spawn to `/health` 200. "TTFT" is time to the first streamed token of a 32-token prompt with thinking off. "Chat tok/s" is the server's own `predicted_per_second` for that reply (172 tokens). pp512 and tg128 come from `llama-bench` (3 repetitions).

| Machine | CPU, RAM | OS | Engine | Read MB/s (cache) | Load s (cache) | TTFT s | Chat tok/s | pp512 t/s | tg128 t/s |
|---|---|---|---|---|---|---|---|---|---|
| M3 Max (internal SSD) | Apple M3 Max, 128.0 GiB | macOS 26.6.2 | metal | 4803 (f_nocache-only) | 0.9 (none) | 0.08 | 81.4 | 1267.4 | 83.0 |
| M3 Max, CPU only (internal SSD) | Apple M3 Max, 128.0 GiB | macOS 26.6.2 | metal (cpu-only) | 8197 (f_nocache-only) | 3.1 (none) | 0.26 | 6.3 | 183.9 | 16.6 ± 4.4 |

How to read these:
- **Both reads were warm.** The file had just been downloaded and `sudo purge` needs a password, so the page cache held it. `F_NOCACHE` stops new pages from being cached but still serves pages already in RAM. These read numbers say nothing about a stick.
- **The CPU-only row is noisy.** Four other agents were compiling Rust on the same machine (load average 38). Repeated CPU-only chat requests with identical flags gave 20.5, 19.8, 7.6, 7.0, 7.3, and 17.8 tok/s. The llama-bench stddev (±4.4) shows the same thing. Treat it as "an M3 Max CPU does 7 to 20 tok/s", not as a proxy for an i5.
- **Through the real launcher**, from an image built by `scripts/make-stick.sh` (engine inside `Prep Stick.app`): model SHA-256 check 1.3 s, then engine ready 3.8 s after the launcher started it.
- Load modes, warm cache, Metal: `--load-mode auto` (mmap) ready in 0.53 s with 3.4 GB RSS; `none` and `dio` ready in about 1.05 s with 4.5 GB RSS.

### Harness

- `scripts/spike/bench.sh STICK_ROOT [--label NAME] [--cpu-only] [--json-out FILE]` (macOS, Linux). Needs `python3`; helper is `scripts/spike/benchlib.py`.
- `scripts/spike/bench.ps1 -StickRoot E:\ [-Label NAME] [-CpuOnly] [-JsonOut FILE]` (Windows). **Unverified on Windows:** it was reviewed by reading only and has never run. Expect fixes on first use.
- Page cache handling: Linux drops the model's pages with `posix_fadvise(DONTNEED)` before the read and before the load (no root needed). macOS runs `sudo -n purge` if sudo needs no password (run `sudo -v` first), otherwise it only sets `F_NOCACHE` and labels the result `f_nocache-only`. Windows reads with `FILE_FLAG_NO_BUFFERING`; for a cold load, replug the stick first.
- Output: one markdown row plus a JSON object with every number, the cache method used, and `gate1.load_under_30s` / `gate1.tok_s_8_plus`.

## Remaining test machines

From the plan's test hardware list. Fill in one row per run.

| Machine | CPU, RAM | OS | Engine | Read MB/s (cache) | Load s (cache) | TTFT s | Chat tok/s | pp512 t/s | tg128 t/s |
|---|---|---|---|---|---|---|---|---|---|
| Baseline laptop (Gate 1) | 2020-era Intel i5, 8 GB, no GPU | Windows 10/11 | cpu | | | | | | |
| Apple Silicon Mac, from stick | | macOS | metal | | | | | | |
| Intel Mac (macOS 13.3+) | | macOS | metal (CPU + Accelerate on x86_64) | | | | | | |
| Windows 10 | | Windows 10 | cpu / vulkan | | | | | | |
| Windows 11 | | Windows 11 | cpu / vulkan | | | | | | |
| Windows with AMD or Intel GPU | | Windows | vulkan | | | | | | |
| Windows with NVIDIA GPU | | Windows | cuda / vulkan | | | | | | |
| Ubuntu | | Ubuntu 22.04+ | cpu / vulkan | | | | | | |
| Fedora | | Fedora | cpu / vulkan | | | | | | |
| Debian | | Debian 12+ | cpu / vulkan | | | | | | |

Sample sticks (sustained sequential and random read, exFAT): none tested yet.

## Large tier candidates (sizes from Hugging Face file listings, not downloaded)

| Model | Repo | Q4_K_M file | Size | License |
|---|---|---|---|---|
| Qwen3.5 9B | `unsloth/Qwen3.5-9B-GGUF` | `Qwen3.5-9B-Q4_K_M.gguf` | 5,680,522,464 bytes (5.29 GiB) | Apache 2.0 (`Qwen/Qwen3.5-9B` card) |
| Qwen3.5 9B | `bartowski/Qwen_Qwen3.5-9B-GGUF` | `Qwen_Qwen3.5-9B-Q4_K_M.gguf` | 6,169,341,984 bytes (5.75 GiB) | Apache 2.0 |
| Gemma 4 12B | `unsloth/gemma-4-12b-it-GGUF` | `gemma-4-12b-it-Q4_K_M.gguf` | 7,121,861,440 bytes (6.63 GiB) | Apache 2.0 (`google/gemma-4-12B-it` card, license link `ai.google.dev/gemma/docs/gemma_4_license`) |
| Gemma 4 12B (QAT) | `google/gemma-4-12B-it-qat-q4_0-gguf` | `gemma-4-12b-it-qat-q4_0.gguf` (Q4_0, not Q4_K_M) | 6,975,879,296 bytes (6.50 GiB) | Apache 2.0 |

Stick math with the Standard model plus the unsloth Qwen3.5 9B: 2.55 + 5.29 = 7.84 GiB of models. With Gemma 4 12B instead: 9.18 GiB. Both fit the plan's 9 to 11 GB estimate. The Gemma 4 license link points at a Gemma page rather than an Apache LICENSE file; read it before choosing Gemma.

## Portability findings (b12110 release archives)

These came out of inspecting the archives and running them in containers. Details in `docs/engine.md`.

- **Windows engine needs the Visual C++ runtime** (`MSVCP140.dll`, `VCRUNTIME140.dll`, `VCRUNTIME140_1.dll`). The llama.cpp zips do not include it. A clean Windows install may not have it. Plan: ship the DLLs app-local in each engine folder (`packaging/windows/vcruntime/`, not filled yet).
- **Linux engine needs `libgomp.so.1`** (GCC OpenMP). Missing from minimal Ubuntu 22.04/24.04 and Debian 12 images; present in Fedora 41. Bundling it next to `llama-server` works (RUNPATH is `$ORIGIN`); tested in an Ubuntu 24.04 container. `scripts/fetch-engine.sh --libgomp` does this.
- **Linux engine links the host's OpenSSL 3** (`libssl.so.3`, `libcrypto.so.3`) for its model download feature. Missing from a minimal Debian 12 image. It also needs glibc 2.34 and GLIBCXX_3.4.30, so Ubuntu 22.04, Debian 12, and Fedora 36 are the oldest that can run it (GLIBCXX_3.4.30 comes with GCC 12; in containers, Ubuntu 22.04 and 24.04, Debian 12, and Fedora 41 had no libstdc++ gaps). Building our own Linux engine (OpenSSL off, older glibc) would remove both limits.
- **CPU builds pick their CPU variant at runtime.** In an amd64 container with AVX2 the server logged `loaded CPU backend from /e/libggml-cpu-haswell.so`. One CPU folder covers AVX2 and baseline hosts.
- **noexec is real.** On a `noexec` tmpfs in Ubuntu 24.04, running `llama-server` straight from the "stick" failed with `Permission denied`. `start-linux.sh` copied to `~/.cache/prepstick/<version>/` and ran from there, including when started with `sh`.
- macOS builds need macOS 13.3+ (`minos 13.3`) and are ad hoc signed only; we re-sign them.

## Still owed from the Phase 1 checklist

- Baseline laptop run (Gate 1), from a real stick.
- Stick read speeds per sample stick, exFAT.
- mmap against copy-to-local-disk on the slowest stick.
- Apple Silicon from a stick, Intel Mac, Windows with Vulkan, Linux runs.
- macOS app bundle running from exFAT and `._` file behavior (the image builder strips xattrs and `._` files, but no exFAT stick was tested).
- Linux noexec on real Ubuntu, Fedora, and Debian installs (container test only so far).
- mistral.rs comparison (only if it takes under a day). Not started.
- Stick supplier shortlist and the engine decision (`llama-server` sidecar is in use; no alternative was benchmarked).
