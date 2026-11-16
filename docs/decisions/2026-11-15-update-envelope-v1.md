# Update file envelope, format 1, in its own crate

- Date: 2026-11-15
- Status: accepted

## Decision

- The frozen reader lives in a new crate `crates/update`, package `prepstick-update`, used by the launcher. It has no network code and no TLS crate. The test-only builder sits behind the `builder` feature (and `cfg(test)`), which the shipped launcher never enables.
- Format 1 is specified byte by byte in `docs/update-file-format.md`. The choices made there:
  - Signatures are Ed25519 (`ed25519-dalek` 3, BSD-3-Clause, strict verification) over SHA-256 of everything before the signature block (magic, format version, header length, header). The header holds `body_sha256`.
  - Chunk nonces are derived, not stored: the file's random 16-byte `nonce_prefix` plus the chunk index (u64 LE). The associated data binds the index and a last-chunk flag.
  - The header lists every launcher with its platform, path, size and SHA-256 (`launchers`), and the body tar starts with those launchers.
  - Wrapped content keys bind the recipient key id as associated data.
  - The body is a plain tar stream (`tar` 0.4, default features off).

## Why

- A separate crate keeps the frozen part small and testable on its own, and keeps the builder out of the launcher.
- Derived nonces: each file has a random content key, so nonce reuse cannot happen; storing a nonce per chunk would add 24 bytes per chunk and give an attacker one more field to edit. Binding the index and the last flag makes reordered, dropped and cut-off chunks fail at their position.
- The per-chunk tags only prove knowledge of the content key, which any leaked launcher key gives away. The signed `body_sha256`, checked as the body streams, is what makes the body authentic. The new launcher must see the stream succeed before it commits anything.
- The launcher hashes in the signed header let the old launcher trust the new launcher after reading only the start of a 5 GB file, instead of hashing all of it first.
- Alternatives that lost: per-chunk stored nonces (larger, editable); signing the whole file (needs a full read before anything is shown); age or minisign formats (more parsing in the frozen part, and the wrapped-per-launcher-key scheme still needed).

## Follow-up

- The 1.0.0 launcher binary must be saved as a test fixture for each OS once 1.0.0 is built (phase U1 in the plan).
