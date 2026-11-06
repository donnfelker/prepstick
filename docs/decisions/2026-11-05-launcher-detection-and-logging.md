# Launcher hardware detection and logging

- Date: 2026-11-05
- Status: accepted

## Decision

- GPU names and VRAM come from sysinfo's `Gpus` (DXGI on Windows, sysfs plus pci ids on Linux, IOKit on macOS). Software renderers (llvmpipe, Microsoft Basic Render Driver) are dropped. On Apple Silicon the CPU brand names the GPU when none is listed.
- Vulkan and CUDA availability is a library probe: `LoadLibraryExW` with `LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_SEARCH_SYSTEM32` on Windows (no DLL code runs), `dlopen` on Linux. These are launcher-only and not in `HostInfo`.
- Logs: `data/logs/prepstick.log` and `data/logs/engine.log`, each capped at 5 MiB; at the cap the file moves to `<name>.1` and a new one starts. Stderr logging is on in debug builds and on macOS and Linux release builds (where a terminal user can see it), off in Windows release builds (no console).

## Why

sysinfo was already a dependency and needs no admin rights. Separate registry or sysfs readers would duplicate it. Probing the driver library is the cheapest signal that a GPU build can start.
