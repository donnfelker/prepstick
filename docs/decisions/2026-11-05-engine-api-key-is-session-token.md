# Engine API key is the session token

- Date: 2026-11-05
- Status: accepted (server sends the Bearer header as of the integration pass)

## Decision

The launcher starts llama-server with `LLAMA_API_KEY` set to the per-session token (the same value as `AppConfig.session_token`), in the environment, not argv. The app server must send `Authorization: Bearer <session_token>` on every engine request except `GET /health`.

## Why

`docs/engine.md` recommends a key so other local programs and web pages cannot use the engine. Reusing the session token needs no change to `AppConfig` or `EngineState`: the server already has it, and anyone holding it can already use the app. A separate engine key would need a new contract field.

## Follow-up

The server agent adds the Bearer header to its engine client. Until then chat requests get `401` from the engine. If a separate key is wanted, add `engine_api_key` to `AppConfig` and supersede this record.
