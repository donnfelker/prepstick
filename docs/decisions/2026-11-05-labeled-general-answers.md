# Labeled general answers when the library has nothing

- Date: 2026-11-05
- Status: superseded by 2026-11-05-grounded-sources-by-overlap.md (detection), warning copy and UI unchanged

## Decision

When the library has nothing relevant, the model answers from its training data instead of declining. The app, not the model, labels these answers: any finished answer with no sources shows a warning under it: "Heads up: this answer comes from the model's training data. There's no source on this stick to check it against, so use caution and verify anything important."

An answer counts as general when any of these is true:
- the model cited nothing (it never read an article);
- the model called the `no_library_match` tool;
- the answer's opening sentences say the library did not cover it, or that it is from general knowledge (`citations::says_general_answer`).

For general answers the server drops the sources list, because articles the model opened along the way did not support the answer.

## Why

Donn's call: a strict "library only" answer made the app feel empty, especially with the small seed library. A label shown by the app cannot be skipped the way a model-written disclaimer can.

What lost:
- A `[general]` text marker at the start of the answer. Qwen3.5 4B placed it mid-answer or left it out, and once it leaked into the visible text.
- Relying on the `no_library_match` tool alone. The 4B model called it in 1 of 3 off-library questions. The tool stays for larger models and as a clear signal when used.

Tested on Qwen3.5 4B with six questions: three off the library (bowline knot, capital of Australia, sourdough starter) all got the warning and no sources; three on the library (water storage, power outages, fridge food) kept their sources.

## Follow-up

- An answer that hedges ("the library doesn't say exactly, but...") while still using an article will be labeled general. This errs toward caution; revisit if it happens often.
- Revisit whether health and safety questions should stay library-only once the safety eval (Phase 3) runs.
