# UI dev mock is a Vite dev-server plugin

- Date: 2026-11-05
- Status: accepted

## Decision

`ui/mock/plugin.ts` implements every endpoint in `docs/api.md` with in-memory data and is mounted by `npm run dev` (Vite `configureServer`). Env vars: `PREPSTICK_MOCK_LIBRARY_ONLY=1` (also `npm run dev:library-only`), `PREPSTICK_MOCK_FAIL=1`, `PREPSTICK_MOCK_LOAD_MS`, `PREPSTICK_MOCK_WARNING=1`. `PREPSTICK_NO_MOCK=1 PREPSTICK_PROXY=http://127.0.0.1:<port>` points the dev server at a real Prep Stick server instead. The mock never runs in `vite build` output.

## Why

One process and one port for UI work, no extra Node server to start. A plugin shares Vite's middleware stack, so streamed SSE and multipart uploads behave the way the real server's will.
