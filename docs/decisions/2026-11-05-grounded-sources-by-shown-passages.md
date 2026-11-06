# Sources scored on the text the model saw, weighted by word rarity

- Date: 2026-11-05
- Status: accepted (supersedes `2026-11-05-grounded-sources-by-overlap.md`)

## Decision

1. **Only text the model saw counts.** The citation tracker records every passage a tool showed the model, with its text as shown: each `search_library` hit (up to 500 characters) and each passage `read_article` returned (the window of up to 6,000 characters around the requested passage). `show_article` opens an article for the user but shows the model no text, so it never makes a source on its own. An article the model never saw is never cited, and an opened article is scored only on the passages it was shown, never on the whole article.
2. **The unit is one tool result.** Each search hit is scored on its own, and each `read_article` call is scored on the passages it returned, joined. An article's score is its best tool result. The source links to the passage in that result that matches best on its own.
3. **Words are weighted by rarity.** Each answer content word weighs `ln((N + 1) / (n + 1))`, where `N` is the number of passages in the index (474,498 in Essentials) and `n` the number that contain the word, counted with the index's own FTS5 tokenizer (`Library::word_frequencies`). "water" (in 23,114 passages) weighs 3.0, "australia" (6,704) 4.3, "canberra" (none) 13. The score is the weighted share of the answer's content words found in the tool result.
4. **A source needs a score of at least 0.55 and at least 3 distinctive shared words**, a distinctive word being in at most 0.5% of passages (`GROUNDING_MIN`, `DISTINCTIVE_MIN`, `DISTINCTIVE_MAX_SHARE` in `crates/library/src/citations.rs`).
5. The server logs one `grounding:` line per answer (article, passage, score, distinctive count, `*` for a source). `PREPSTICK_GROUNDING_DUMP=<file>` appends the answer and every shown passage as JSON, for re-measuring; it is off unless set. `eval grounding --library <index> <run files>` re-scores stored run files.
6. Points 2 to 4 of the old record (no opening line in the prompt, filler trimmed from general answers, the search reminder on each question) still apply. Only point 1 changes.

## Why

The overlap rule scored the answer against the whole article. Long WikiMed articles contain most common words, so off-library answers got sources: "Who won the 1998 World Cup final" cited a football glossary passage about 1986, "capital of Australia" cited "Water supply and sanitation in Australia", "poem about autumn leaves" cited "Carotenoid", and the general-answer warning did not show.

### Measurements (Essentials index, 2026-11-05/06)

**Live, Qwen3.5 4B through the real app** (`evals/grounding/`): the 20 off-library questions in `evals/questions-offlibrary.json` plus the 36 round 2 questions, each answer dumped with the exact passages it was shown.

| Answers | Best tool-result score / distinctive words |
|---|---|
| Off-library, not supported by what the model saw (17) | 0.06 to 0.42 with 3+ distinctive words (highest: sourdough 0.37, Lake Superior 0.30); 0.63/0 ("capital of Australia") and 0.67/1 (NBA court length) fail the distinctive rule |
| Off-library questions the library does answer (3) | longest river 0.74/3 (a Brazil water article says the Amazon is second longest after the Nile), bowline 0.71/9 and clove hitch 0.56/6 (Army ATP 3-50.21 knots appendix) |
| Round 2 library questions (32 with tool text) | 0.08 to 0.82; 15 at 0.55/3 or more, 20 at 0.50/3 or more |
| Round 2 answer not supported by its passage | minor burn 0.50/4 (general first aid; the passage only classifies burn depth) |

Scoring each passage alone (what was first tried) gave no separation: supported answers that drew on two or three passages of one read scored 0.3 to 0.5, the same range as off-library answers. Scoring the whole tool result fixed most of that.

**Stored eval answers** (180 answers: round 1 and round 2 on Essentials, three models; tool arguments are not stored, so searches were replayed from their labels and reads guessed from the old sources): answers the old rule already treated as general scored 0.0 to 0.42 (16 with tool text); answers the old rule cited spread from 0.1 to 0.9, and 56 of 118 stay cited at 0.55/3. Output: `evals/grounding/2026-11-06-stored-answers-rescored.tsv`.

**No clean margin.** The highest unsupported answer with 3+ distinctive words scored 0.50 and the lowest clearly supported one 0.51 (flooded road, quoting Ready.gov's "six inches of moving water"). So the threshold is 0.55, on the side that shows the warning: no off-library or unsupported answer in either data set gets a source, and about a quarter of library answers that mix the article with general knowledge (fridge food 0.53, flooded road 0.51, flood insurance 0.51) now show the general-answer warning instead. For a stick used in emergencies, a missing source is the safer error than a false one.

**Check on the final build** (`evals/grounding/2026-11-06-offlibrary-final-qwen3.5-4b-q4_k_m.json`): of the 20 off-library questions, 16 got no source and the warning. 4 got one source, each supported by the passage the model was shown: longest river (Brazil water article: Amazon "second longest after the Nile"), bowline and clove hitch (ATP 3-50.21 knots appendix), Mona Lisa (WikiMed "Science and inventions of Leonardo da Vinci": "most famous for his paintings such as the Mona Lisa"). The verifier's three false sources (1998 World Cup, capital of Australia, autumn poem) got none.

The run files in `evals/grounding/` record the sources the app showed at the time: the first two used an earlier per-passage threshold of 0.5, the final one the rule above.

## Follow-up

- Re-measure with the Large tier models and on a bigger question set; the live data is one model and 56 answers.
- If too many library answers lose their sources, the options are the ones in the old record: a short second model call that judges support, or a model that follows tool instructions better.
