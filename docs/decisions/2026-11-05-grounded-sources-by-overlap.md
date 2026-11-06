# Sources decided by word overlap, filler trimmed from general answers

- Date: 2026-11-05
- Status: superseded by 2026-11-05-grounded-sources-by-shown-passages.md

## Decision

1. **Sources come from what the answer says, not what the model claims.** After an answer, the server checks each article the model opened or that `search_library` showed it, and keeps it as a source only when at least half of the answer's content words appear in that article (`citations::answer_overlap`, `GROUNDING_MIN = 0.5`). An answer with no grounded sources is a general answer and the UI shows the general-answer warning.
2. **The prompt no longer asks for an opening line.** Rule 4 says: call `no_library_match`, then answer from general knowledge, and do not mention the library or add a warning.
3. **The server trims filler the model writes anyway** at the start of an answer (`answer_filter.rs`): sentences that only say the library had nothing ("The library doesn't cover this.", "...but not on knots."), a following "It only covers..." sentence, a short "I can answer from general knowledge instead.", a leading "Based on general knowledge," and a dangling "However,".
4. **Each new question carries "(Search the library before you answer.)"**, sent to the engine only. Without it the model stopped searching later in a chat, because stored history has no tool calls.

## Why

Donn asked for general answers without the "The library doesn't cover this." line, since the banner already says it. Qwen3.5 4B reports on itself poorly: it called `no_library_match` in about 1 of 3 off-library questions, opened unrelated articles and then answered from memory, and answered from search snippets without opening anything. Text markers (`[general]`, a fixed opening sentence) were unreliable or showed up in the answer. Word overlap does not depend on the model following instructions.

## Results

Measured on the seed pack: 50 stored answers split at 0.52 to 0.92 (library) versus 0.47 or less (general). In live runs of 9 questions with follow-ups, 7 to 8 of 9 got the right sources each run. Misses seen:
- a short follow-up answered from the library scored under 0.5 and got the warning;
- a sourdough answer (flour and water) matched the Ready.gov water article and listed it.

## Follow-up

- Re-measure the threshold once the real library packs land and in the Phase 3 safety eval. The margin is thin.
- If misses matter, options are: a second short model call that judges whether the answer used the article, or the Large tier model, which follows tool instructions better.
