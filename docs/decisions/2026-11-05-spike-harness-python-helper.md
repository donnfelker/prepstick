# Spike harness uses bash plus a Python 3 standard-library helper

- Date: 2026-11-05
- Status: accepted

## Decision

`scripts/spike/bench.sh` orchestrates and `scripts/spike/benchlib.py` (standard library only) does timing, page-cache eviction, health polling, and the streamed chat request. Windows uses a separate `bench.ps1`.

## Why

Bash alone cannot time a streamed response well on macOS (`date` has no sub-second format), and `posix_fadvise(DONTNEED)` for an unprivileged cold read on Linux is a one-liner in Python. `python3` ships with macOS (Command Line Tools) and with Ubuntu, Fedora, and Debian desktops.
