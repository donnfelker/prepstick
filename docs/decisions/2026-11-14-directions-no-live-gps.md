# Directions without live GPS

- Date: 2026-11-14
- Status: accepted

## Decision

Directions do not use the browser's live position. The start is a point the user picks: the "I'm here" spot (placed by tapping the map), a place found by search, or a tap on the map. The directions panel and the `get_directions` tool say so when no start is set ("The app has no GPS: use I'm here or tap the map"). There is no "follow me" mode and no re-routing as the user moves.

## Why

Browsers only expose `navigator.geolocation` in a secure context. `http://127.0.0.1` counts as secure, so the laptop could ask for its position, but a laptop's position comes from Wi-Fi network lookups, which need the internet. On a phone over Wi-Fi (Workstream C) the page is `http://<LAN IP>`, which is not a secure context, and Prep Stick ships no TLS (no certificate the phone would trust without installing one), so the phone browser refuses geolocation outright. The phone is the device that has a GPS chip, and it is the one that cannot use it from our page. Building a position feature that works only on the laptop, where it mostly cannot work offline either, would mislead.

Alternatives that lost: a self-signed certificate (the phone shows a full-page warning and many browsers still block geolocation on it, plus TLS crates are banned from the dependency tree); asking the user to type coordinates from another app (possible today by searching or tapping; not worth a separate field).

## Follow-up

Revisit if a native phone app is chosen (a business decision, out of scope in the v1.1 plan): a native app can read GPS offline and could pass the position to the app server.
