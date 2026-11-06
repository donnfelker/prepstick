# Heartbeats carry page visibility

- Date: 2026-11-06
- Status: accepted

## Decision

The UI sends `{ "visibility": "visible" | "hidden" }` (from `document.visibilityState`) with each heartbeat: every 5 s, and once right away on `visibilitychange`. On `pagehide` it sends `{ "visibility": "closing" }` with a `keepalive` fetch. Each heartbeat sets a quit deadline: 30 s after a `visible` or `closing` heartbeat, 1 hour after a `hidden` one (`ServerOptions::hidden_heartbeat_timeout`). A heartbeat with no body counts as `visible`.

## Why

Chrome's intensive throttling limits timers in a tab hidden for 5 minutes to about one a minute, and some browsers freeze or discard background tabs. With one 30 s timeout, a backgrounded tab quit the app. Telling the server the tab is hidden, before throttling starts, keeps the app up while the user is in another tab. Closing the tab still quits about 30 s later because of the `closing` heartbeat; if that never arrives (browser crash, discarded tab), the app quits an hour after the last hidden heartbeat.

Alternatives that lost:

- A long-lived connection (an open SSE stream) as the liveness signal. It drops on tab close, but browsers also close or suspend connections of frozen and back-forward-cached pages, and it needs care with the HTTP/1.1 connection limit per host. More moving parts for the same result.
- One long timeout for everyone. Closing the tab would leave the engine running for that long.
- Web Workers for the timer. Chrome throttles those less, but frozen pages stop them too.

## Follow-up

If two tabs are open, the last heartbeat wins. A hidden tab and a visible tab interleave fine (the visible one keeps the short deadline fresh; when it closes, the hidden one's next beat sets the long one).
