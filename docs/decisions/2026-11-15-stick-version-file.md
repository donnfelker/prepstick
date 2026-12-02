# `VERSION` at the stick root: version, then build date

- Date: 2026-11-15
- Status: accepted

## Decision

`scripts/make-stick.sh` writes `VERSION` at the stick root with two lines: the stick version (semver, from `--version` or `[workspace.package]` in `Cargo.toml`) and the build date in UTC (`YYYY-MM-DD`):

```
1.0.0
2026-11-15
```

The launcher reads it (`prepstick_common::StickInfo`) and reports `stick: { version, built }` in `/api/status`. With no `VERSION` (dev runs) it uses its own `CARGO_PKG_VERSION` and its build date (`PREPSTICK_BUILD_DATE`, set by `crates/launcher/build.rs`; `SOURCE_DATE_EPOCH` wins when set). A `VERSION` without a date line takes the binary's date. `bin/linux-x64/VERSION` (used by `start-linux.sh` for its cache folder) is unchanged.

## Why

- One file, readable by a person and by shell scripts, and the last file an update writes (plan, "Applying safely").
- The build date drives the stale-stick notice; the version drives the update version rules.
- A second file (`BUILT`) or JSON were the alternatives; two lines is simpler and `head -1 VERSION` still gives the version.
