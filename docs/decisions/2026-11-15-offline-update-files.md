# Updates are encrypted, signed files read by the launcher; free for now

- Date: 2026-11-15
- Status: accepted (Donn, 2026-11-15)

## Decision

A stick is updated from a `.prepstick-update` file the user downloads however they like. The launcher on the stick finds it at start (on the stick or in the computer's Downloads folder), verifies its Ed25519 signature, decrypts it (XChaCha20-Poly1305, content key wrapped for every launcher key ever shipped) and applies it. Every update file is complete, so a stick at any older version updates straight to the newest. Updates are free; there are no accounts or license keys. Design: `docs/plans/2026-11-15-stick-updater.md`.

## Why

- Prep Stick stays offline: nothing in it connects to the internet, so the "no outbound connections" rule needs no exception and no TLS crate enters the tree.
- An encrypted file can't be unpacked and run without a stick. Donn accepts that a technical owner can pull a launcher key out of the binary; leaked keys are handled by giving new launchers a new key.
- Sticks sit in drawers for years. Complete update files plus an installer that comes from the new file (the old launcher only verifies and decrypts) mean one update works from any version.

Alternatives that lost:
- A README telling the user to copy files by hand: risks overwriting `data/`, half-copied files, and no integrity check on 5 to 23 GB of files.
- An online updater app: needs a network exception, TLS, a self-updating updater and a signed release index, for little gain over a downloaded file.
- Plain zip downloads: anyone could run the app without a stick.
- Paid updates: not planned yet; would need per-stick keys and a server.

## Follow-up

- Decided with Donn 2026-11-15: split the library index per pack (`docs/decisions/2026-11-15-library-index-per-pack.md`); back up all of `data/`, photos included, before each update; update files and the download page at `updates.prepstick.ai`, on Cloudflare R2.
- Key custody: Donn holds the private keys in his password manager, with an offline second copy; updates are built and signed on his own computer, never in CI.
