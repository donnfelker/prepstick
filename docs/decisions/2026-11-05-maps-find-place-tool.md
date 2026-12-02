# find_place model tool

- Date: 2026-11-05
- Status: accepted

## Decision

The chat offers `find_place(query, near?)` next to the library tools when a gazetteer is installed. With `near`, the server resolves it to a settlement and sorts matches by straight-line distance from it; without `near`, it uses the user's "I'm here" spot if set. When the model puts both in `query` ("hospital near Weaverville") the server splits it. The tool returns up to five matches with coordinates and km and mile distances, says the distances are straight-line, and tells the model not to guess when nothing matches. The server sends a `show_place` event (`name`, `kind`, `lat`, `lon`, `zoom`) for the best match. The system prompt gets one paragraph naming the region and when to use the tool. The tool runs in `crates/server/src/maps_api.rs`, not through `LibraryBackend`, so the library trait is unchanged.

## Why

There is no routing, so straight-line distance is the honest measure, and saying so in the result keeps the model from presenting it as driving distance. Splitting a combined query covers small models that ignore the optional argument. In the end-to-end run, Qwen3.5 4B called `search_library`, then `find_place` with `near: "Weaverville"`, and answered with Mission Hospital at 8.3 miles straight-line.

## Follow-up

Answers that use only `find_place` have no library sources, so the UI hides the "general answer" warning when the answer has a place link. The library or UI owner may want a cleaner rule for this in `answer.ts`.
