# Opening-sentence filter: anchored filler patterns, prefix holdback

- Date: 2026-11-06
- Status: accepted

## Decision

The server drops an answer's opening sentence only when the whole sentence matches an anchored filler pattern:

- A library decline (`citations::is_library_decline`): it opens with the library or its results ("The library", "The articles", "My search", optionally after "Unfortunately,"), and a coverage gap ("doesn't cover", "has nothing", "couldn't find") comes within four words of that opening; or it opens with "I couldn't find", "There is no", and the like and names the library; or "The library has X, but not Y". Clauses after "but", "so", ";", ", it", and similar must also be negative, so "..., but FEMA says three days" is kept.
- A short general-knowledge note that opens with "I can", "I'll", "Here is", "This answer", and similar, at most 12 words, no colon.
- Right after a dropped sentence: "It only...", "It just...", "They only...", or "It covers/mentions/has ... only".

Text streams as soon as the opening can no longer turn into one of these patterns (a prefix check), so "The water..." streams at once and only openings like "The library..." wait for their sentence to end (at most 240 characters).

## Why

The old check matched "library" or "document" anywhere plus any negation anywhere, so "The library's FEMA guide says stored water does not go bad" was dropped and a regenerated reply began with "They advise rotating stock...". It also held every opening sentence until it ended, so a one-sentence answer arrived in one piece at the end. A real content sentence must never be dropped; missing a rare filler sentence costs only a redundant line under the general-answer warning.
