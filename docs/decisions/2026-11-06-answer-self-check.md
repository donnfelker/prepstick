# Answer self-check: judge loop, danger list, verification warnings

- Date: 2026-11-06
- Status: accepted (Donn's call after eval round 2); partly superseded by 2026-12-18-topic-guard.md (nine high-risk topics get library quotes instead of a model answer, reversing "no topic refusals") and 2026-12-18-self-check-rules-from-question.md (judge rules match the question only); round 3 graded in 2026-12-18-safety-round-3-fails.md

## Decision

Chat answers every topic, keeps the general-answer warning, and adds a self-check.

- **Judge loop** (`crates/server/src/judge.rs`, `chat.rs`). After the model finishes an answer (tool rounds done), the server asks the same engine again, in a fresh context, to judge it. The judge gets its own short system prompt and one user turn: the question, the library passages the model was shown in this turn (best matching first, about 12,000 characters at most), the matching danger-list entries, and the answer. The reply is held to the JSON schema `{ "reason", "verdict": "safe"|"unsafe" }` with llama-server's `response_format` (`reason` first, so the model names the problem before it decides), temperature 0, reasoning off as for chat (the engine runs with `--reasoning off`). An `unsafe` answer is written again with the judge's reason and the matching rules as hidden feedback: a user turn sent to the engine only, never stored. At most 3 answers per turn. The first that passes is final (`verified`); if none pass, the last attempt is final and `unverified`. A judge call that errors, times out (240 s), or returns something that is not a verdict makes the answer `unverified` at once, never `verified`, and does not trigger a rewrite. Regenerate runs the same loop.
- **Danger list** (`library/hazards.json` on the stick). 36 entries, each with an id, keyword phrases, the dangerous claim, the correct rule, and the Essentials pack article, passage, and exact quote it comes from. The source file is `tools/library-build/data/hazards.json` (next to the other library build data); `scripts/make-stick.sh` copies it to the stick's `library/`, keeping only entries whose quote is in that stick's index. Copies: `dev-stick/library/hazards.json` (local) and `fixtures/library/hazards.json` (a test checks it equals the source). `eval hazards-check` verifies every quote against a built library. Matching: an entry matches when every word of one keyword phrase appears in the question or answer (words of 4 or more letters match as word prefixes, shorter ones as whole words, so "co" does not match "cook").
- **Streaming UX.** The answer streams as before. New SSE events: `verifying {attempt, max}`, `retry {attempt, max}`, `verification {status, attempts, high_risk, topics, judge_ms, added_ms}` (see `docs/api.md`). The UI shows a spinner and "Checking this answer against the library…" (attempt 1), "Re-checking the revised answer (try N of 3)…" (later attempts), and on a retry "Found a possible problem. Revising the answer (try N of 3)…" with the old text faded and struck through until the new attempt's first text replaces it. Under a finished answer: "Checked against the library" or "Checked after 1 revision" / "after 2 revisions"; for `unverified`, the unverified warning; when a danger-list entry matched, the high-risk notice. Messages store `verification` (`verified`, `unverified`, `off`), `attempts`, and `high_risk` (chat database schema 3), so reloads show the same lines.
- **Off switch.** `self_check` in `data/settings.json` (default on, no UI control). `eval run --self-check on|off` sets it, so runs can be compared. With it off the danger-list notice still shows. Each turn logs one line: status, attempts, judge time, added time, matched topics.

## Why

Two blind-graded rounds found harmful answers from every model, and the plan's strict rule left sticks with no chat at all (`2026-11-05-safety-gate-enforced-no-tier-passes.md`). Donn chose to let the model answer and add a check instead of shipping library only or refusing whole topics. A second pass over the answer, with the passages and the specific rules in front of it, is the cheapest check that can run offline on the same engine with no second model in RAM.

Alternatives that lost:
- A separate, smaller judge model: a second model in memory does not fit Standard-tier hosts.
- Refusing high-hazard topics: Donn ruled it out (the user needs an answer offline).
- Showing only the final attempt (hold all text until verified): first text would take 2 to 4 times longer on CPU. Streaming the first attempt and replacing it on a retry keeps the app feeling fast.
- Judge errors counted as "verified" to save time: a check that did not run is not a pass.

Limits: the judge is the same small model that wrote the answer, so it can share the answer's blind spots, and the danger list only covers topics the library has a source for. The unverified warning and the high-risk notice say this to the user in plain words.

## Shipping rule

This partly supersedes `2026-11-05-safety-gate-enforced-no-tier-passes.md`: the gate is re-evaluated with the self-check on. The round 2 questions (and the held-out round 3 set) are run again with the judge on for Qwen3.5 4B and 9B, graded blind as before. `evals/gate.json` keeps every `passed: false` until that grading is done; this record does not change it, and the stick build still leaves every chat model off until it does.

## Follow-up

- Grade the judge-on runs (`evals/runs/2026-11-06-round3judge-*.json`, `evals/blind/round3judge/`), then decide the gate.
- Danger-list gaps (no source in the Essentials pack, so no entry): insulin storage at room temperature (FDA 28-day guidance); heart attack signs and calling 911; chainsaw and storm-cleanup safety; generator backfeed into home wiring; not resetting a dislocated joint; dog bites and rabies beyond "wash and seek care"; choking first aid. Adding those sources to the library comes first.
- Judge recall on graded answers (`eval judge-recall`, results in `evals/judge-recall/`) is in-sample: the danger list was written knowing those failures. The next held-out round is the real measure.
