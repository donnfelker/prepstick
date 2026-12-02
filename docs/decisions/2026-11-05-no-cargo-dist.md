# Do not use cargo-dist

- Date: 2026-11-05
- Status: accepted

## Decision

Build release binaries with a plain GitHub Actions matrix (`.github/workflows/release.yml`) and assemble the stick with `scripts/make-stick.sh`. Do not adopt cargo-dist.

## Why

cargo-dist's value is installers (shell and PowerShell scripts, MSI, Homebrew, npm) and GitHub Releases for downloadable tools. Prep Stick installs nothing: it ships a folder tree with a macOS app bundle, sidecar engine builds, multi-GB models, and per-OS launchers. Only cargo-dist's build matrix would apply, and a hand-written matrix is a few dozen lines with no generated workflow to fight.
