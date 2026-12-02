# Engine falls back to CPU after GPU crashes and hangs

- Date: 2026-11-06
- Status: accepted
- Supersedes: `2026-11-05-launcher-engine-order-and-fallback.md` (the retry and crash rules; build order is unchanged)

## Decision

The launcher builds a start plan from the engine candidates. When every candidate uses the GPU (macOS ships only the Metal build; `--backend vulkan` forces one), the last build is added again in CPU-only mode (`--device none`).

- Exit before `/health` is 200: retry the same build once with a new port, then the next entry. The last entry retries until the restart budget (3) is spent.
- No 200 within the health timeout (a hang): no second try of the same build. A GPU entry goes straight to the first CPU entry; a CPU entry goes to the next entry; the last entry gets one retry.
- A build that cannot be run at all: next entry at once.
- After Ready, a crash restarts the same build up to 3 times. After that a GPU entry falls back to the first CPU entry (skipping other GPU builds); a CPU entry ends in `EngineState::Failed`.

`EngineJob::health_timeout` carries the timeout so tests can shorten it.

## Why

A GPU build that reaches Ready and then crashes (driver bugs, out of VRAM on a long context) used to restart 3 times and fail, with no CPU try, so chat stopped on hosts where the CPU build works. A hanging GPU start used to wait the full health timeout twice (about 8 minutes for a 4B model) before CPU. A hang is a driver problem, not a port race, so retrying it only adds minutes. Jumping from a crashing or hanging GPU build straight to CPU, instead of to the next GPU build, avoids a second slow failure on the same driver stack.
