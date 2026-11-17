# tar, libc and windows-sys in the workspace dependencies

- Date: 2026-11-16
- Status: accepted

## Decision

`tar` (0.4.46, no default features), `libc` (0.2.191) and `windows-sys` (0.61) are declared once in the root `[workspace.dependencies]`. `crates/update`, `crates/apply` and `crates/launcher` use `workspace = true`; each crate still picks its own `windows-sys` features.

## Why

AGENTS.md keeps shared versions in the root. `tar` is used by the frozen reader (`crates/update`) and the apply engine, which must read the same body. Moving `crates/update` to `tar.workspace = true` at the same version and features changes no code and no resolved dependency (`Cargo.lock` is unchanged), so the frozen reader behaves as before. The alternative, leaving `crates/update` alone, would leave two pins to keep in step by hand.
