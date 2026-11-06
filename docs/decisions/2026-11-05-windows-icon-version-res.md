# Windows icon and version info from a committed .res file

- Date: 2026-11-05
- Status: accepted (lead, 2026-11-05)

## Decision

`packaging/icons/make-icons.sh` (macOS) turns `packaging/icons/prepstick.svg` into `packaging/windows/prepstick.ico`, writes `packaging/windows/prepstick.rc` (icon plus VERSIONINFO: product name, version from `Cargo.toml`), and compiles it with `llvm-rc` to `packaging/windows/prepstick.res`. All three are committed. `crates/launcher/build.rs` passes the `.res` to the MSVC linker as an input. The asInvoker manifest still comes from the linker flags in `2026-11-05-windows-manifest-via-linker.md`; the `.rc` has no manifest, so the two do not clash.

## Why

A plain icon and real version info make the exe look like a normal program in Explorer and in antivirus reputation checks. A committed `.res` needs no resource compiler at build time, so cargo-xwin cross builds from macOS and plain `cargo build` on Windows both work, which was the reason the manifest record avoided `embed-resource`. Both `link.exe` and `lld-link` accept `.res` inputs. Verified: the cross-built exe has ICON, GROUP_ICON, VERSIONINFO, and MANIFEST resources.

## Follow-up

Rerun `make-icons.sh` when the version changes; `release.yml` fails when `prepstick.rc` and `Cargo.toml` disagree. Replace the placeholder icon (the UI favicon) with a designed one before launch.
