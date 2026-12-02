# show_place opens the map from a link in the answer

- Date: 2026-11-05
- Status: accepted

## Decision

On a `show_place` event the chat adds a "Show <name> on the map" button under the answer that opens `#/map?lat=..&lon=..&z=..&name=..`; the map flies there and draws a labelled ring. The chat does not switch to the map by itself. The places are kept only in the open tab, not saved with the message.

## Why

Jumping to the map in the middle of an answer would hide the answer being written. The map is too heavy to open in the side panel used for articles. Saving places with messages would change the chat schema owned by the server agent; the answer text already names the place.

## Follow-up

If places should survive a reload, add a `places` column next to `sources` in the messages table.
