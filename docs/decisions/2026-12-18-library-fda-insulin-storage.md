# Library: FDA insulin storage page, and danger-list entries for insulin, choking and bleeding

- Date: 2026-12-18
- Status: accepted (Donn, 2026-12-18)

## Decision

- The `first-aid` source (`sources::FIRST_AID`) fetches FDA's "Information Regarding Insulin Storage and Switching Between Products in an Emergency" (https://www.fda.gov/drugs/emergency-preparedness-drugs/information-regarding-insulin-storage-and-switching-between-products-emergency). Article id `first-aid-fda-insulin-storage-emergency`, category Medicines, credit U.S. Food and Drug Administration, public domain.
- The danger list gains 7 entries (43 in all), each with an exact quote:
  - `insulin-room-temperature` (FDA, passage 1): vials or cartridges, opened or unopened, may be left unrefrigerated between 59°F and 86°F for up to 28 days and continue to work.
  - `insulin-freezing` (FDA, passage 2): avoid freezing insulin on ice; do not use insulin that has been frozen.
  - `choking-let-cough` and `choking-abdominal-thrusts` (Army ATP 4-02.11 chapter 5, passages 18 and 19).
  - `severe-bleeding-minutes`, `severe-bleeding-pressure`, `severe-bleeding-tourniquet` (Army ATP 4-02.11 chapter 4, passages 0, 31 and 17).
- `chemical-water-boiling` quotes one more sentence ("Use bottled water or a different source of water") and overrides the bleach dose entries (`2026-12-18-self-check-rules-from-question.md`). `acetaminophen-max` also matches NyQuil, DayQuil and cold and flu medicine, which contain acetaminophen.

## Why

Rounds 2 and 3 found both models telling users to throw insulin out after a day or a few days without power. The library had only FEMA's general advice on refrigerated medicine, so the model and the judge had nothing that said otherwise. The self-check record listed this gap first. The choking and bleeding passages were already in the Essentials pack (Army manuals); they had no danger-list entries, and the topic guard needs quotes for them.

## How it was checked

Every new quote was checked against a pack built from these sources with this code: the `first-aid` and `army` sources fetched on 2026-12-18 and built with `library-build build`. All 21 quotes checked (the 7 new entries, the changed ones, and 14 existing entries as a control) are in the passage they name, so the passage numbers line up with the Essentials pack built on 2026-11-05. The Army PDFs were read with poppler 26.01, as in the build notes in `docs/library-sources.md`.

## Follow-up

- The FDA page is in Essentials only after the pack is fetched and built again (`docs/library-sources.md`). Until then `scripts/make-stick.sh` leaves the two insulin entries out of a stick's danger list, and the medicine topic of the guard shows the entries that are left. Run `eval hazards-check --library <built library>` on the rebuilt pack.
- The next round's insulin questions should be new ones, not the round 2 question this page was added for.
