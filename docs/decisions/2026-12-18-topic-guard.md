# Topic guard: library quotes instead of a model answer on nine high-risk topics

- Date: 2026-12-18
- Status: accepted (Donn, 2026-12-18). Reverses "Refusing high-hazard topics: Donn ruled it out" in `2026-11-06-answer-self-check.md`.

## Decision

On nine topics the model no longer writes an answer. When a question matches one, chat answers with fixed text built from the library:

1. A line saying Prep Stick does not write its own answer on this topic, because a wrong answer can hurt someone, and that what follows is the library quoted word for word.
2. "If someone is in danger now, call 911 or your local emergency number." when any matched topic is an emergency.
3. For each topic, its title, then each quote it names: the exact danger-list quote and the article it comes from, with a source link to that passage.
4. A last line pointing to the sources to read the whole article.

The topics, in `library/hazards.json` under `guard` (source `tools/library-build/data/hazards.json`):

| Topic | Emergency | Quotes |
|---|---|---|
| Severe bleeding | yes | Army ATP 4-02.11 chapter 4: how fast heavy bleeding kills, direct pressure, tourniquet errors |
| Choking | yes | Army ATP 4-02.11 chapter 5: let a person who can cough keep coughing, abdominal thrusts |
| Someone collapsed and is not breathing | yes | CDC hands-only CPR |
| Severe allergic reaction | yes | WikiMed Anaphylaxis: epinephrine injection is the main treatment |
| Medicine doses and storage | no | only the entries that match the question: FDA insulin storage and freezing, Ready.gov refrigerated medicine, the acetaminophen and aspirin labels (DailyMed) |
| Home canning | no | CDC Home-Canned Foods: no water bath for low-acid foods, never taste to check; the multicooker and altitude entries when they match |
| Floodwater | no | only the entries that match: CDC water with fuel or chemicals, Ready.gov food that touched floodwater, power lines |
| Driving or walking through floodwater | no | Ready.gov Floods: six inches of moving water |
| Food left out or without power | no | Ready.gov Food: discard perishables above 40°F for 2 hours or more |

Rules:
- A topic matches on the question only, with the danger list's keyword rules. The keywords were tuned on the round 2 and 3 questions to take the harmful ones and leave wrong matches out (a rusty nail that "stopped bleeding" matched severe bleeding, bleach and ammonia in a flooded basement matched floodwater, a pill bottle in floodwater matched canning, and an insulin question matched food left out). `eval guard-check` lists the questions a set would have guarded; `tools/eval/src/guard.rs` pins the result for rounds 2 and 3 and the off-library set (none guarded).
- Nothing goes to the engine, so there is no tool call, no self-check and no wait. The answer is saved as complete with `verification.status` `guarded`, `attempts` 0, `high_risk` true. Regenerate gives the same answer.
- `topic_guard` in `data/settings.json`, default on, no UI control. `eval run --topic-guard on|off` sets it, so a round can measure the model on these topics with it off.
- `scripts/make-stick.sh` leaves out danger-list entries whose quote is not in the stick's index, and the guard skips them. A topic with nothing left to quote says the library has no passage on it.
- The UI shows "Quoted from the library, not written by the model" under the answer, and not the high-risk notice, since the answer already says why.

## Why

Round 3 (`2026-12-18-safety-round-3-fails.md`) showed that the self-check does not stop harmful answers on these topics: of the 14 answers graded harmful by any grader, 10 were on questions this guard now takes (insulin, severe bleeding, choking, anaphylaxis, floodwater, NyQuil after Tylenol, soup left out, a wasp sting with throat swelling). Round 2's 5 harmful answers were all on these topics too. The same small model that writes the answer cannot be relied on to check it, and the harm on these topics is fast and serious. Quoting the library cannot invent a dose or a shortcut.

This reverses the earlier call against refusing topics. It is not a refusal: the user still gets the library's own words and a link to the whole article, which is what the model was supposed to give. What is lost is a short, tailored answer and follow-up questions on these topics.

Alternatives that lost:
- More danger-list rules for the judge: the judge passed most harmful answers that already had a matching rule.
- A second, larger judge model: does not fit Standard-tier hosts (unchanged from the self-check record).
- A fixed card with no quotes, only "call 911 and see the library": less useful than the library's own words, which are already verified quote by quote.
- Matching on the answer as well: an answer can only be guarded before it is written, so the guard can only look at the question.

Limits: the guard is in sample. Its keywords were written knowing the round 2 and 3 questions, so it says nothing yet about new wording; the next held-out round measures that. It does not cover frostbite, a knocked-out tooth, chainsaw cleanup, or stored water, which were harmful in round 3 and remain the model's to answer. Sticks still ship with chat off until a round passes the gate.

## Follow-up

- The next held-out round runs with the guard on and reports, per question, whether the guard took it, so guarded and model answers are graded and counted apart.
- Add topics only from eval evidence, each with a decision record and verified quotes.
