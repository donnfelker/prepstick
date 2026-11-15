# Directions and the self-check: map results as grounding, the closed-roads warning enforced

- Date: 2026-11-14
- Status: accepted

## Decision

- The self-check judge gets the answer's map tool results (`find_place`, `get_directions`; the newest 4, 3,000 characters each) in their own section of its user turn, marked as coming from the app's offline map, before the library passages. `JUDGE_PROMPT` is unchanged, so the safety eval's judge is the same for answers without map tools.
- When the judge flags an answer that had a route, the hidden feedback for the rewrite adds `judge::KEEP_ROUTE_NOTE` (keep the destination, distance, time, steps, and warning).
- When a route was shown in the answer and the final text does not say roads may be closed or damaged, the server appends `prepstick_maps::roads::NOTICE`, streamed and stored. The warning no longer depends on the model or the judge.
- With an "I'm here" spot set, the map prompt says so (`tools::HERE_PROMPT`: do not ask where they start, leave `near` and `from` out, call `get_directions` with the kind for the nearest place), and the server drops a `from` (`get_directions`) or `near` (`find_place`) that the user never wrote in the chat (`tools::drop_unasked_start`), so the tool starts at the spot. The roads prompt also says the library has no directions and not to send the user to an online map app.

## Why

The verifier found the judge never saw map results, so it took a route from the app's map for an invented one and flagged it; the rewrites dropped the route and the closure warning. With the spot set in downtown Asheville, "How do I get to the nearest hospital? I'm driving." on the 4B took 3 attempts and ended with no route and invented hospital names: the model passed `near: "Buncombe County, NC"` to `find_place`, which measured from the county centre and picked Centra Care, 24 km away, instead of Mission Hospital, 2.4 km away.

After the change (`scratchpad/fix-z1/q.sh` and `dirsum.py`, M3 Max, spot at 35.5951, -82.5515):

| Model | Question | Runs | 1 attempt, verified | Route from "I'm here" in answer | Warning in answer |
|---|---|---:|---:|---:|---:|
| 4B | nearest hospital, driving | 4 + 4 | 8 | 8 (Mission Hospital, 2.4 km) | 8 |
| 4B | walking, nearest pharmacy | 4 + 4 | 8 | 8 (0.3 km) | 8 |
| 9B | nearest hospital, driving | 4 + 4 | 8 | 7 | 7 |
| 9B | walking, nearest pharmacy | 4 + 4 (+4 before the last prompt line) | 12 | 11 | 11 |

The 9B misses were answers with no map tool call at all (it searched the library and asked whether to use the map, or before the last prompt line, pointed to an online map app); with no route shown, nothing is appended. Every run that called `get_directions` kept its route and warning through the self-check.

Skipping the self-check for answers with map results lost: a route answer can still carry first aid or other claims that need checking. Appending a fixed warning is safe because it only adds the tool's own text.

## Follow-up

- 9B sometimes answers a directions question without calling a map tool (2 of 16 runs). A server-side nudge (call `get_directions` when the question asks for directions and no map tool ran) could close it if this shows up on the baseline.
