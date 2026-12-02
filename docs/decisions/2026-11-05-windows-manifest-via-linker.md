# Windows asInvoker manifest via linker flags

- Date: 2026-11-05
- Status: accepted

## Decision

`crates/launcher/build.rs` passes `/MANIFEST:EMBED` and `/MANIFESTUAC:level='asInvoker'` to the MSVC linker for Windows MSVC targets. It does nothing on macOS and Linux, and prints a warning on windows-gnu.

## Why

The linker writes and embeds the manifest itself, so no resource compiler (`rc.exe`, `llvm-rc`) and no extra crate (embed-resource, winresource) is needed. Those crates need a resource compiler at build time, which breaks cross-checks from macOS. The only goal is no admin prompt, which the UAC fragment covers.

## Follow-up

If the exe later needs an icon, version info, or a full manifest (DPI awareness, long paths), switch to a resource file and supersede this record. Confirm on a Windows test machine that no UAC prompt appears.
