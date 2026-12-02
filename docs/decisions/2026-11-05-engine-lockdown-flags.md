# Lock the engine to the app server: API key, localhost CORS, no web UI

- Date: 2026-11-05
- Status: accepted

## Decision

Start `llama-server` with a random per-session API key in the `LLAMA_API_KEY` environment variable (not on the command line), `--cors-origins localhost`, `--no-ui`, `--offline`, and `--host 127.0.0.1`. Never pass `--tools`, `--agent`, `--mcp-servers-*`, `--connect`, or any download flag.

## Why

By default b12110 accepts any origin and needs no key (it warns about this at startup), so any web page open in the user's browser could post to the engine's port. With the key set, `/v1/*`, `/props`, and `/slots` return 401 without it, while `/health` stays open for the launcher's polling (verified). The environment keeps the key out of `ps` output. `--no-ui` removes the built-in chat page, which would bypass our UI, its disclaimer, and its sources.
