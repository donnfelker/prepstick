# PMTiles served with our own Range handler

- Date: 2026-11-05
- Status: accepted

## Decision

`GET /maps/<file>.pmtiles` is an axum handler in `maps_api.rs` that supports one byte range per request (`a-b`, `a-`, `-n`), answers `206` with `Content-Range`, `416` with `bytes */<len>` past the end, and `200` with the whole file when there is no Range header, several ranges, or another unit (RFC 9110 allows ignoring Range). Bodies stream in 256 KB chunks. Only `.pmtiles` files that `Maps::open` listed are served, by plain file name. The route sits behind the same session guard as the rest of the app; the browser's same-origin fetch sends the cookie.

## Why

`tower-http` `ServeFile` handles ranges but needs `tower` as a new dependency to call it from a handler, and gives less control over which files are reachable. The pmtiles client only sends single ranges. Streaming keeps memory flat for whole-file reads of multi-GB files.
