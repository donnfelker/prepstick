# Extra API error codes and library status fields

- Date: 2026-11-05
- Status: accepted

## Decision

Additions to docs/api.md, all additive:

- `403 bad_host` for a wrong `Host` header; `401 unauthorized` for a missing or wrong token.
- `503 library_unavailable` from library and document endpoints when the library failed to open. Chat still works without tools.
- Uploads: `413 too_large` over 50 MB, `415 unsupported_type` for anything other than PDF, .txt, or .md. A name clash saves as `name (2).ext`.
- `/api/status` `library` gains `available` (bool) and `error` (string or null).
- `PUT /api/settings` with a `model_id` this host cannot run returns `400`.

## Why

The contract named the success shapes but not these failures. The UI needs a code to tell "library missing" apart from "no results".
