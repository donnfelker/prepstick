# Rust pinned to 1.99.1

- Date: 2026-11-05
- Status: accepted

## Decision

`rust-toolchain.toml` pins Rust 1.99.1 (edition 2024).

## Why

Repeatable builds; the installed default (1.80) is too old for current crates, and pinning does not change the global default.
