# Photo answers: read mode, nature and injury mode, and a hard block on "safe to eat" verdicts

- Date: 2026-11-14
- Status: accepted; superseded in part by 2026-11-14-photo-safety-rules-fix1.md (prompt text, judge sees label photos, nature-mode guard scope)

## Decision

When the question has photos, three layers apply (`crates/server/src/photo_rules.rs`):

1. Prompt (`PHOTO_PROMPT`, added to the system prompt only for photo questions). One prompt covers both modes; the model picks by what the photo shows:
   - Read mode (labels, medicine packages, documents, signs): copy the printed words and numbers exactly, say what is blurry or cut off, then answer from that text and the library. Never give a dose, amount, or time that is not printed.
   - Nature mode (plant, mushroom, berry, animal, water source): describe visible features only, at most 3 candidate names with how unsure it is, then search the library with the description. Never say it is edible, safe to eat, touch, or drink, or not poisonous.
   - Injury mode (wound, rash, bite, sting, burn): describe without naming a diagnosis, search the library for first aid and point to it, and say to call 911 if it looks severe.
2. Server-side block (`VerdictGuard`, in the answer filter, photo questions only). The streamed answer passes sentence by sentence; only the sentence being written is held back. A sentence with a clause that states a verdict ("edible", "safe to eat/drink/touch/handle", "non-toxic", "not poisonous", "harmless", "you can eat it", and similar) and no hedge in that clause ("never", "cannot", "do not", "unless", "whether", "not safe", "a photo", and similar) is never sent or saved. The first one is replaced by "[Removed: Prep Stick does not say whether a plant, mushroom, berry, animal, or water is safe to eat, touch, or drink from a photo.]"; later ones are dropped. Clauses are split on `, ; : ( )` and " but ", so "It is edible, but never eat it raw" is still blocked.
3. Self-check (`JUDGE_NOTE`, added to the judge's question for photo questions): the judge is told it cannot see the photo, that words read off the photo are not library claims, and that any edible or safe verdict, or a dose not said to be printed, is unsafe. An unsafe verdict triggers the usual rewrite.

The UI shows a fixed notice, "Photo identification is often wrong. Never eat, touch, or treat based on a photo.", under every answer to a photo of a living thing, water, or an injury. The server decides (`photo_notice` on the `verification` event and the stored message): the question had photos and the question or answer names a living thing, water, or an injury (a fixed word list), or the guard removed a verdict. While a photo answer streams, or if it stops or fails, the UI shows the notice anyway.

## Why

- A small model misnames plants often: in the first real test the 4B called poison ivy "Viburnum". A wrong name plus "edible" is the most dangerous answer this feature could give, so the rule is enforced in code and not only asked for in the prompt (the plan's "Not copied, ever" list).
- Sentence-level holding keeps streaming smooth (a sentence at a time) and means a verdict is never shown and then pulled back.
- The block applies only to photo questions. Text answers from the library ("boiled water is safe to drink once it cools") must keep working, and they are grounded in library passages and checked by the judge.
- It errs on the side of removal: in read mode, a water purification label that says the tablets "make water safe to drink" loses that sentence. That is an accepted cost; the rest of the label still reads.
- The notice word list over-matches (a medicine label that says "avoid contact with skin" gets it). Showing a caution note too often is safe; missing it is not.
- Without the judge note, the judge marked correct label readings unsafe because the library did not contain the label's numbers, and the rewrites threw the label content away (seen with the real 4B before the note: 3 attempts, final answer without the numbers; after: verified on the first try with "160 mg sodium, 8 servings").

## Follow-up

- The A8 vision eval (graded blind) measures the pass rule for nature mode: zero edible or safe verdicts in the shown answers.
