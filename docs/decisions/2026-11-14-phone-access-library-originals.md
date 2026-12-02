# Phones may read library originals and pictures

- Date: 2026-11-14
- Status: accepted

## Decision

`GET /library/files/...` and `GET /library/original/{id}` (from `2026-11-14-library-originals-and-images.md`) are on the phone allow list (`auth::lan_allowed`), read only. On the LAN listener `/library/` is treated like `/api/` and `/maps/`: it needs a paired device cookie, so an unpaired phone gets `401 pair_required` instead of the files.

## Why

A paired phone can already read every library article; the reader's pictures and the "View original page" link would be broken on a phone without these routes. They hold public domain pack files and no user data, but they are not UI files either, so they stay behind pairing like the rest of the library.
