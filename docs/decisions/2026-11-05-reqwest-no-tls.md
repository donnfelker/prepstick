# Engine HTTP client without TLS

- Date: 2026-11-05
- Status: accepted

## Decision

The app server talks to llama-server with reqwest, TLS features off, loopback URLs only. cargo-deny bans TLS crates.

## Why

The spec says the binary ships with no network client for anything but localhost; without TLS it cannot make HTTPS calls.
