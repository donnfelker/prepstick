# Map places are saved with the answer and count as its source

- Date: 2026-11-05
- Status: accepted

## Decision

- Every place `find_place` shows during an answer is saved with that message: chat schema version 2 adds `messages.places` (JSON, default `[]`), migrated through `PRAGMA user_version`. `GET /api/chats/{id}/messages` returns `places` for every message.
- The UI treats map data as a source. An answer with places shows a "From the offline map" line with a "Show <name> on the map" link for each, live and after reload, and shows the general-answer warning only when the answer has neither library sources nor places.
- The map page shows the linked place with a marker and offers "Save as pin". The model never writes pins itself.

## Why

Places lived only in the browser session, so a reloaded chat lost the map links, and the UI hid the general-answer warning for any answer with a place without saying where the answer came from. The place is real data from the stick's gazetteer, so the honest label is "From the offline map", kept like library sources are.
