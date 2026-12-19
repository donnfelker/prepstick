# Large tier is Qwen3.5 9B; Gemma 4 12B dropped

- Date: 2026-11-06
- Status: accepted; the safety gate line is superseded by 2026-12-19-chat-always-on.md

## Decision

One model family for now. The Large tier model is Qwen3.5 9B Q4_K_M (sha256 `03b74727…b7e8`). Gemma 4 12B is removed from the dev stick manifest, the safety gate file and the model sources list. The release manifest (`packaging/models/manifest.json`) lists the 4B (Standard) and the 9B (Large).

The safety gate still applies: `scripts/make-stick.sh` leaves the 9B off a stick until `evals/gate.json` marks it passed.

## Why

Donn chose to keep one model family. Fewer models means one prompt, one tool-calling behavior and one license (Apache 2.0) to test and review. The 9B is also 1.4 GB smaller than Gemma 4 12B. Gemma had fewer harmful answers in round 2 (1 against 1 to 3), but neither passed, so the eval did not decide it.

## Follow-up

- Gemma eval runs and grades stay in `evals/` as history.
- Speed of the 9B on real Large tier hardware is still unmeasured (Gate 1 hardware tests).
