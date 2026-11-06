# A streaming answer is stored as "stopped" until it finishes

- Date: 2026-11-05
- Status: accepted

## Decision

When a reply starts, the server inserts the assistant message with `status: "stopped"` and empty content. It updates the content at most every 2 seconds while streaming, and writes the final text, sources, and `complete` (or `error`) at the end. A client disconnect or shutdown writes the partial text with `stopped`.

## Why

docs/api.md only defines `complete`, `stopped`, and `error`. Saving in-progress replies as `stopped` means a crash or a yanked stick leaves an honest status with no extra state for the UI to handle. A separate `streaming` status was the alternative; it would need cleanup on the next start and a new value in the contract.
