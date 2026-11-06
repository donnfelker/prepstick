# Gate 1 waived for software work

- Date: 2026-11-05
- Status: accepted

## Decision

Phase 2 code (launcher, server, UI) is built before the Phase 1 spike runs on the 8 GB, no-GPU baseline laptop.

## Why

Donn's call. The gate tests model speed on weak hardware, not code shape; the launcher, server, and UI survive a failed spike.

## Follow-up

**Still owed:** run `scripts/spike` on the baseline laptop from a real stick and confirm 8+ tok/s and under 30 s load before Phase 4 (Pilot batch). If it fails, rethink the Standard tier.
