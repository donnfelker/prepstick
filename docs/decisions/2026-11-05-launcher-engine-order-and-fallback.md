# Engine build order, retries, and fallback

- Date: 2026-11-05
- Status: superseded by 2026-11-06-engine-fallback-after-crash-and-hang.md

## Decision

- Order: macOS uses `engine-metal` only. Windows and Linux try CUDA (if `nvcuda.dll` / `libcuda.so.1` loads), Vulkan (if `vulkan-1.dll` / `libvulkan.so.1` loads), CPU-AVX2 (if the CPU has AVX2), then CPU-baseline. Builds missing from the stick are skipped.
- CPU backends also accept a shared `bin/<platform>/engine-cpu/` folder (one build with every ggml CPU variant, per `docs/engine.md`). The same binary is never tried twice.
- `--backend <slug>` makes that build the only candidate.
- A failed start (exit before `/health` is 200, or no 200 within 120 s plus 4x the estimated load time) is retried once with a new port, because a busy port makes llama-server exit after loading. Then the next build is tried. A build that cannot be run at all falls back at once.
- After Ready, a crash restarts the same build, up to 3 times, then `EngineState::Failed`.
- CPU-only runs pass `--device none` (not `--gpu-layers 0`, which `docs/engine.md` found slower on Metal). Intel Macs run the macOS build CPU-only, since the x64 archive has no Metal library.
- Load progress is estimated from elapsed time against file size at an assumed 100 MiB/s, capped at 0.95 until ready.

## Why

GPU builds can fail on hosts with old or broken drivers; falling back keeps chat working. Retrying once avoids dropping to CPU over a port race. Forcing a single build with `--backend` makes testing a specific build predictable.
