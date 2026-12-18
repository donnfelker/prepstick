# Waive the chrono "unmaintained" advisory in cargo-deny

- Date: 2026-12-18
- Status: accepted

## Decision

`deny.toml` ignores RUSTSEC-2026-0543 ("chrono is unmaintained"). Every other advisory still fails `cargo deny check`. The same change updates the locked crates that had new advisories or were yanked: curve25519-dalek 5.1.0 (RUSTSEC-2026-0620), serde_json 1.0.157, url 2.5.9 (RUSTSEC-2026-0592), and the yanked pin-project-lite, serde, serde_core and serde_derive.

## Why

The advisory says chrono has no maintainer and no safe upgrade. It reports no vulnerability. chrono is a direct dependency of six crates (`library`, `maps`, `server`, `eval`, `library-build`, `map-build`), used for dates and timestamps, so `unmaintained = "workspace"` makes it fail the gate. Moving to `jiff` or `time` touches about 30 call sites; that is its own change, not part of a lockfile update. Turning off unmaintained checks for the whole workspace lost: it would hide the next one.

## Follow-up

Replace chrono with `jiff` or `time`, then remove the ignore entry.
