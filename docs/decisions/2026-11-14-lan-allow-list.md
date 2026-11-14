# What a paired phone may do: an allow list

- Date: 2026-11-14
- Status: accepted

## Decision

Requests on the LAN listener pass an allow list (`auth::lan_allowed`) after the device check. Anything not on it is `403 computer_only`, including routes added later.

Phones may:

- read status, about, and settings (`GET /api/status`, `/api/about`, `/api/settings`);
- send heartbeats;
- use chats fully (`/api/chats` and everything under it: list, create, rename, delete, send, regenerate);
- read the library and maps (`GET` under `/api/library`, `/api/maps`, `/maps`);
- add and remove their own documents and the shared ones (`/api/documents`);
- add, edit and remove map pins and the "I'm here" spot.

Phones may not (computer only): quit (`/api/quit`), change settings (`PUT /api/settings`: model, model cache, self-check, hybrid search, theme), switch models, or anything under `/api/lan` (phone access on or off, pairing codes, the device list, removing devices).

Heartbeats: each phone has its own quit deadline. Prep Stick quits when the computer's deadline has passed and no phone's deadline is ahead. A phone in use keeps Prep Stick running; a phone closing its tab only ends its own deadline.

The phone UI hides the controls it cannot use (Quit, model switcher, settings other than a note) and says they are on the computer.

## Why

A paired phone is a person the owner chose to let in, so chats, the library, documents and pins are shared like on the computer. Quitting, model changes and phone access itself change what everyone else gets, so they stay with whoever has the computer in front of them. A phone could otherwise turn off the self-check or pair more phones.

An allow list, not a block list, because other workstreams add routes (voice upload, originals, directions). A new route stays computer-only until someone decides phones should have it and adds it to `lan_allowed` and the table in `docs/api.md`.

Why phone heartbeats count: the computer's tab is often hidden or the screen locked while a phone is in use; with the hidden-tab timeout of one hour, Prep Stick would quit under the phone. A per-phone deadline, rather than one shared deadline, stops a phone's `closing` heartbeat from cutting the computer's long hidden-tab deadline down to 30 seconds.

Alternatives that lost:

- Read-only phones. Asking questions is the point, and that writes chats.
- Per-device permissions. More UI for little gain at this size.
- Phone theme saved on the server. Theme is per screen, and `PUT /api/settings` carries engine settings; the phone follows its system theme.
