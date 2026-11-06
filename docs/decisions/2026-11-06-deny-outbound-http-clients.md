# cargo-deny bans outbound HTTP clients and reqwest's network features

- Date: 2026-11-06
- Status: accepted

## Decision

`deny.toml` bans, besides the TLS crates: `ureq`, `isahc`, `curl`, `curl-sys`, `surf`, `attohttpc`, `minreq`, `awc`, `http-client`, `ehttp`. `[[bans.features]]` denies reqwest's `default`, TLS (`default-tls`, `native-tls*`, `rustls*`), `http3`, `hickory-dns`, `socks`, and `system-proxy` features. reqwest stays: it is the loopback client to llama-server. The CI `deny` job (`cargo deny check`) already runs on every push and pull request.

## Why

The plan asks for a check that no outward HTTP client gets in. Banning TLS alone still allowed a plain-HTTP client crate. Denying reqwest's features keeps a dependency from quietly turning on TLS or proxy lookups through feature unification.

## Follow-up

The CI job has not run on GitHub yet; `cargo deny check` passes locally (cargo-deny 0.20.2).
