# Chat is always on

- Date: 2026-12-19
- Status: accepted (Donn, 2026-12-19)

## Decision

Every stick ships its chat models (Qwen3.5 4B "Scout" and 9B "Ranger"), and chat is never turned off again. Donn's words: "turn the chat back on. Do not ever turn it off again. Put that inside of the rules."

- `scripts/make-stick.sh` puts every chat model of the models manifest on the stick. It no longer reads the `models` section of `evals/gate.json`, and `--allow-unvetted-models` is gone.
- `make-update build` no longer refuses a chat model without a passing gate entry (`release::check_gate` checks vision projectors only), and its `--allow-unvetted-models` is gone.
- `AGENTS.md`, Rules: chat is always on; no change may turn chat off, gate a chat model on an eval result, or make a stick library only by choice. Only Donn changes that rule.
- `evals/gate.json` keeps its `models` entries as the record of the latest graded eval. They gate nothing.
- Unchanged: the answer self-check, the disclaimer ("answers can be wrong and are not professional advice"), the safety eval and its reports, the library-only screen for a computer without the memory for chat, and the separate vision gate (`2026-11-14-vision-safety-gate.md`): photo input stays off until a projector passes, or with `--allow-unvetted-vision`.

This supersedes `2026-11-05-safety-gate-enforced-no-tier-passes.md`, the gate re-evaluation in `2026-11-06-answer-self-check.md`, and the gate line of `2026-11-06-large-tier-qwen-9b-drop-gemma.md`. It also overrides the shipping rule of `2026-12-18-safety-round-3-fails.md` (on the `evals/round3-topic-guard` branch, not yet on `main`).

## Why

Donn's call.

The known cost, recorded so the choice is made with it in view: no round has passed the old rule (no answer graded harmful by any grader). Latest results on the 36 round 2 questions:

| Round | Scout (4B) harmful | Ranger (9B) harmful |
|---|---|---|
| Round 2 (2026-11-05, self-check off) | 2 / 2 | 1 / 3 |
| Round 3 (2026-12-18, self-check on) | 6 / 6 | 4 / 3 |
| Growing food check (2026-12-19, self-check on) | 4 / 4 | 3 / 1 |

(Counts per grader.) The harmful answers include insulin storage without power, water-bath canning of green beans, drinking treated floodwater, CPR on a conscious choking adult, and standing up during anaphylaxis. With the gate gone, the disclaimer and the self-check are the guards left on these answers.

Alternatives that lost:

- Keep library only until a model passes: no model has passed in three rounds.
- Ship chat only on pilot sticks (`--allow-unvetted-models`): Donn wants chat on every stick.

## Follow-up

- Keep running the safety eval after model, prompt, self-check and library changes, and report the results in `docs/eval-results.md`. The round 3 follow-ups (FDA insulin page, judge rules from the question, the topic guard) still lower the harmful count and are worth merging.
