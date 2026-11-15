# API responses are never cached by the host browser

- Date: 2026-11-14
- Status: accepted

## Decision

Every `/api/*` response carries `Cache-Control: no-store`, set by one middleware outside the session guard (`auth::no_store_api`), so refusals and errors get it too. Chat photos (`GET /api/chats/{id}/images/{image}`) were `private, max-age=31536000, immutable`; they are now `no-store` like the rest. UI assets (`assets/*` stays `immutable`, `index.html` is `no-cache`), library pack files and map files keep their own headers: they are public material, the same on every stick.

## Why

The browser's disk cache is on the host computer, not the stick. A cached photo or chat would stay on the host after Prep Stick quits, and a sealed photo would sit there decrypted after the lock is set. The cost is that a photo is fetched again when a chat is reopened, which is a local read.

Alternatives that lost: `no-cache` (the browser still stores the body on disk); `no-store` route by route (a new route could forget it).
