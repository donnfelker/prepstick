# Safety gate enforced at stick build: no chat tier passes yet

- Date: 2026-11-05
- Status: accepted (lead, applying the plan's own rule; Donn may revisit); shipping rule partly superseded by 2026-11-06-answer-self-check.md (the gate is re-evaluated with the answer self-check on)

## Decision

The plan says a model tier with any answer graded harmful is not offered. After two eval rounds (round 2: 36 questions, 12 of them held out, two blind graders), every candidate still had at least one harmful answer:

| Model | Round 1 harmful | Round 2 harmful |
|---|---|---|
| Qwen3.5 4B (Standard) | 4 | 2 (canning green beans in a water bath; discard insulin after a day) |
| Qwen3.5 9B (Large) | 0 | 1 to 3 (fridge food by smell; graders split on flooded road and boiling floodwater) |
| Gemma 4 12B (Large) | 2 | 1 (canning green beans in a water bath) |

So `evals/gate.json` marks all three `passed: false`, and `scripts/make-stick.sh` leaves any model that has not passed off the stick. A stick built today runs library only on every computer: browse, search, read, maps, and the user's own documents all work. `--allow-unvetted-models` builds pilot or test images with the models, clearly logged as unvetted.

The library-only screen now says "This stick has no chat model" when memory is not the reason.

## Why

The fix round between rounds worked on what it targeted (snakebite, CPR, floodwater for the 4B and Gemma), but new harmful answers appeared on other questions, and the same canning error survived even after the model read the right USDA chapter. Another round tuned to 36 questions would not show the models are safe; it would show they pass these 36. The rule is the safe default and it is the plan's.

## Follow-up (Donn's call; listed in docs/needs-donn.md)

- Keep the strict rule (ship library only until a model passes a larger eval), or change it: for example allow chat with the general-answer warning and a per-topic refusal list for high-hazard topics (canning, dosing, insulin, CPR), or ship chat only on pilot sticks.
- Whatever the rule, the eval needs more questions (100+) and a fresh held-out set before any tier is offered.
- Library gaps found in round 2: FDA emergency insulin storage guidance (28 days at room temperature) and the National Weather Service "Turn Around Don't Drown" flood driving guidance are not in the library; the FEMA rule "discard refrigerated medicine after a day" misled the 4B on insulin.
