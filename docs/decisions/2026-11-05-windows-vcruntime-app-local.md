# Ship the Visual C++ runtime DLLs next to the Windows engine

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05, so Phase 2 packaging can proceed)

## Decision

Copy `MSVCP140.dll`, `VCRUNTIME140.dll`, and `VCRUNTIME140_1.dll` from the Visual C++ redistributable into each `bin/windows-x64/engine-*/` folder (app-local deployment). `scripts/make-stick.sh` copies them from `packaging/windows/vcruntime/` when that folder has them.

## Why

`llama-server-impl.dll` and `llama-common.dll` in the b12110 Windows zips import those DLLs, and the zips do not include them. A clean Windows 10 or 11 machine may not have the redistributable installed, and Prep Stick must not run an installer. Microsoft allows app-local copies of these DLLs.

## Follow-up

Fill `packaging/windows/vcruntime/` from the redistributable on a Windows build machine, check the license terms, and test on a clean Windows 10 VM.
