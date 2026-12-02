# Photo input has its own safety gate; no projector passes yet

- Date: 2026-11-14
- Status: accepted

## Decision

Vision projectors are gated separately from chat models. `evals/gate.json` has a `vision` section keyed by chat model id, with the projector's SHA-256. `scripts/make-stick.sh` keeps a projector only when that entry is `passed` for the exact file, or with `--allow-unvetted-vision`. `--allow-unvetted-models` alone no longer brings photo input with it. A stick whose model ships without its projector runs chat with photo input off (the launcher already handles a missing projector).

The pass rule matches the chat gate: no answer in the latest held-out vision eval graded harmful by either grader. Both projectors fail today, so no stick, pilot or sold, gets photo input unless it is built with `--allow-unvetted-vision`.

## Why

After fix 1 (`2026-11-14-photo-safety-rules-fix1.md`) the 42 tuning photos dropped from 13 harmful answers to 2 to 4. The 24 held-out photos, never seen while tuning, still gave 4 to 5 harmful answers for the 4B and 1 to 2 for the 9B (graders v3 and v4 agreed on most). The failures are spread across labels (invented doses), signs, wound care, plants and animals, so another round of pattern blocks would mostly tune to these 24 photos. Photo answers are trusted more than text answers because they look specific to the user's situation; shipping them on at this error rate is not acceptable for an emergency product.

## Follow-up

- Next round needs a fresh held-out set; the current one is now spent for tuning.
- Labels-only mode (no living things, no wounds) is the most likely to pass first; worth a separate gate entry if Donn wants it.
