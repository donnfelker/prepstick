# Pesticide rule for the growing food manuals

- Date: 2026-12-19
- Status: accepted

## Decision

`Manual::pesticide_rule` (on for the four growing food manuals) runs `gov::drop_pesticides` on each article:

- A `###` section whose heading names spraying, dusting or a pesticide class (`PESTICIDE_SECTIONS`: `spray*`, `dusting`, `insecticide*`, `fungicide*`, `pesticide*`, `herbicide*`) is left out up to the next heading.
- A sentence that names a pesticide product or active ingredient (`PESTICIDE_WORDS`: captan, carbaryl, Sevin, malathion, diazinon, rotenone, pyrethrum, pyrethrins, methoxychlor, DDT, lindane, chlordane, dieldrin, aldrin, heptachlor, toxaphene, parathion, benomyl, maneb, zineb, ferbam, thiram, metaldehyde, Bordeaux, dicofol, Kelthane, Dacthal) is left out.
- A sentence that names a pesticide class (`PESTICIDE_CLASSES`: insecticide, fungicide, pesticide, herbicide, miticide, nematicide, acaricide) is left out unless it warns (`WARNING_WORDS`: not, never, don't, avoid, harmful, toxic, residue, contact, contaminat*, danger*).
- A paragraph left with no sentence goes; a list item keeps its marker.

The fetch prints every section and sentence it leaves out; the 2026-12-19 list is in `docs/library-sources.md` ("Pesticide rule for the growing food manuals"): two R0025 sections ("Sprayers", "Spraying") and one R0025 sentence, 45 AIB 409 sentences, nothing from R0084 or R0041. Tests: `pesticide_rule`, `sentence_split` in `gov.rs`.

## Why

Products and rates from 1977 to 2014 may no longer be registered, and the label of the product in hand is what a gardener must follow. The plan asked for the self-reliance rule (`gutenberg::SECTION_HAZARDS`, `PARAGRAPH_HAZARDS`) or an equivalent. That rule, applied to whole paragraphs, was tried first and left out too much:

- AIB 409 is set in two columns and its OCR merges them, so a paragraph that names a fungicide can run for a page of planting and harvest advice.
- R0041's "Milkweed poisoning" section (which plants poison rabbits) matched `poison*`, and its do-not-feed list item "Forages sprayed or recently in contact with insecticides" is a warning that should stay.
- `PARAGRAPH_HAZARDS` matched R0084's "Boric acid (H3BO3)" as a boron fertilizer, its only hit in these manuals.

So the rule works on sentences, keeps warnings, and leaves `poison*` and `PARAGRAPH_HAZARDS` out. Composting, crop rotation, hand picking, resistant varieties and the rest of each chapter stay.

Known cost: a non-chemical choice named in the same sentence as a pesticide goes with it ("controlled either by spraying with a fungicide or mulching with ... black plastic"), and where the OCR merged columns into one long sentence the whole run goes (one sentence in the potato chapter). Rewriting sentences was not wanted: the library quotes its sources.
