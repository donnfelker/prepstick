# The self-reliance book pack and its safety rules

- Date: 2026-11-16
- Status: accepted (plan W8, `docs/plans/2026-11-16-launch-and-solomon-ideas.md`)

## Decision

A new optional library pack, `self-reliance` ("Self-Reliance Books"): 62 books published before 1931 on farming, gardening, food storage, carpentry, masonry, blacksmithing, knots, woodcraft, animal care, beekeeping, soap, and household skills. Built by `library-build fetch gutenberg --pack self-reliance` (`tools/library-build/src/gutenberg.rs`) from the source list `tools/library-build/data/self-reliance-books.json`. It is left off sticks unless `make-stick.sh --with-pack self-reliance` (the same as `--include-pack`) asks for it.

**Source list and license records.** One record per book: Project Gutenberg id, title, author, year of the edition transcribed (read from its title page or copyright line), and topic. The build refuses a book from after 1930, an unknown topic, or a book that is both listed and left out. Each record also has the `sha256` of the text as reviewed on 2026-11-16 (recorded with `fetch gutenberg --record-hashes`); a text that differs, or a book with no hash, is skipped, so a changed upstream file or a clean-cache rebuild cannot ship text nobody reviewed. A book can list `drop_sections`, headings of sections to leave out. Every article is `license: public-domain` with the credit line "Historical book: <title>, by <author>, <year>. Public domain in the United States (published before 1931)." and `source_url` `https://www.gutenberg.org/ebooks/<id>`, so `LICENSES.md` lists each book. `left_out` in the same file records books looked at and refused, with the reason.

**Fetching.** Texts come from the PGLAF mirror (`https://gutenberg.pglaf.org/cache/epub/<id>/pg<id>.txt`, UTF-8 plain text), one request at a time with 2 seconds between them, through the cached `Http` client (`tools/library-build/out/cache`), so a rebuild makes no requests. Project Gutenberg asks robots to use mirrors and low request rates; the main site was down for maintenance during this build. 62 books, 23 MB of text. Plain text only: no pictures (the knot and forge books refer to figures by number; the captions are kept as "Figure: ..." lines).

**Trademark.** Paragraph 1.E.2 of the Project Gutenberg license lets anyone copy a text that is not under US copyright, but redistributing it "with the phrase 'Project Gutenberg' associated with or appearing on the work" requires their full license (including a royalty when charging). So the fetcher keeps only the text between the `*** START OF` and `*** END OF` lines (header, footer, and license removed) and removes every paragraph inside it that names Project Gutenberg, its proofreaders (pgdp.net, Distributed Proofreaders), or its files, plus "Produced by" credits and transcriber's notes: 210 paragraphs in this build. A book whose text still names Project Gutenberg after this fails the build. The text carries no trademark. The `source_url` (`https://www.gutenberg.org/ebooks/<id>`) is kept as a pointer to where the text came from, in the license list and the citation's "Original" link; whether that link may stay under the trademark terms is open (Follow-up).

**Left out.**

- Whole books: water-bath canning of vegetables and meat (Every Step in Canning, 1920: the method current guidance says can cause botulism; Essentials has the USDA guide), explosives (Farming with Dynamite), distilling, fur dressing with arsenic, a meat-curing seller's guide built on its own chemicals, a 1963 edited reprint, an edition that may be from after 1930 (Woodwork Joints, with pictures dated 1929), two modern books posted with their authors' permission, a superseded bulletin, and a book that is mostly pictures. No medical books were taken.
- Sections of a book whose method current guidance rejects and no hazard word catches (`drop_sections`): "Home Cold-Pack Canning" (Three Acres and Liberty, 1918: water-bath canning of vegetables in a wash boiler, the method that left out Every Step in Canning), and "Canned Fruit Cooked in the Oven" and "Whole Tomatoes" (Parloa, 1917: oven canning). Headings with "cold pack" are left out too.
- Sections and subsections whose heading names disease, illness, remedies, medicine, the sick, antidotes, accidents, wounds, fevers, nursing, health, hygiene, infants or children, doctors and veterinarians, surgery, poisons, insecticides and spraying, explosives, blasting, gunpowder, or firearms (`SECTION_HAZARDS`, whole words; the check covers subheadings inside a chapter, with the subheading's text up to the next one). 40 sections and subsections in all, for example "The Care of Infants", "Accidents and Antidotes", "Care of the Sick" (The American Woman's Home, 1869), "Diseases of the Pig", "Remedy for Their Sting", "Pruning, Spraying, Harvesting", and the subsections "Remedies" and "Disease" (Manual of the Apiary), "Insects and Disease" (Home Vegetable Gardening), "How to Pack a Sick or Injured Man", "Medicinal Soaps".
- Paragraphs that name an old poison, drug, or explosive (`PARAGRAPH_HAZARDS`): arsenic and its salts, Paris green, London purple, hellebore, strychnine, mercury and its salts, cyanide and prussic acid, carbon bisulphide, white and red lead and sugar of lead, formalin, salicylic and boracic acid (old canning preservatives), laudanum, opium, morphine, chloroform, tinctures and drachms, dynamite, gunpowder, nitroglycerin, and asbestos (oven canning pads, pipe covering). 223 paragraphs, most of them white lead, asbestos (28), Paris green (25), and arsenate (16).

**Ranking.** `self-reliance` is in `hybrid::REFERENCE_PACKS` with Full Wikipedia: its passages are ranked in the reference group and their scores multiplied by `reference_pack_weight` (0.5), in hybrid and keyword search (`docs/decisions/2026-11-14-reference-pack-weight.md`). Essentials always ranks above it on the same question.

**Labels and the system prompt.** `hybrid::HISTORICAL_PACKS = ["self-reliance"]`:

- `search_library` marks each hit from the pack "(historical book)"; `read_article` adds "Historical book, published before 1931. Its methods may be unsafe or out of date; prefer a current source and say when a method is historical."
- When the pack is installed, the tools system prompt gets rule 6: "Results marked (historical book) come from books published before 1931. Prefer a current source when one covers the question. If you use a historical book, say the method is historical and may be unsafe or out of date today, especially for food preservation." Without the pack the prompt is unchanged.
- When a passage from a historical pack was shown to the model, its notes that a method is historical are left out when the answer is matched to the passages for its sources (`citations::without_historical_notes`): a paragraph of up to 40 words that says "historical" or "historically", or only that sentence in a longer paragraph. Answers where no historical book was shown are matched whole, as before. In the app (Qwen3.5 4B), answers that added the note the prompt asks for scored 0.45 to 0.52 against the 0.55 threshold and lost their sources, and with them the label; with the note left out, "How should I build the floor of a poultry house?" cites Making a Poultry House (1912) and The Dollar Hen (1911) at 0.59 and 0.79, both labeled. A pickle brining question was answered from the USDA canning guide, not the 1924 bulletin.
- Each `Source` from the pack has `historical: true` (left out of the JSON otherwise), and the chat shows a `HISTORICAL BOOK` caution chip next to it (Field Kit status chip, amber square plus text). Article titles carry the year: "Knots, Splices and Rope Work (1917): Ties and Hitches".

The pack: 1,207 articles (chapters, long chapters split into parts of up to 30,000 characters), 15,106 passages. `index/self-reliance.sqlite` 34.4 MB, `index/self-reliance.vectors.bin` 5.9 MB (bge-small-en-v1.5 Q8_0; 14,909 vectors reused from the first build, 197 passages embedded), markdown copies 19 MB (not put on a stick).

## Why

Retrieval benchmark (`eval retrieval`, `evals/retrieval/labels.json` and `round3-labels.json`, 84 questions; bge-small embedding engine on the CPU, M3 Max shared with other jobs; results in `evals/retrieval/results/2026-11-16-*.json`). Before is the code at `b158ef4` (the base of this branch); after is this branch.

| Index | Search | Code | Tuning hit@5 | MRR | recall@10 | Paraphrase hit@5 | MRR | recall@10 | Round 3 hit@5 | MRR | p50 | p90 |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Essentials only | BM25 | before | 0.771 | 0.588 | 0.463 | 0.375 | 0.248 | 0.201 | 0.650 | 0.522 | 112 ms | 212 ms |
| | | after | 0.771 | 0.588 | 0.463 | 0.375 | 0.248 | 0.201 | 0.650 | 0.522 | 104 ms | 210 ms |
| | hybrid | before | 0.886 | 0.769 | 0.596 | 0.542 | 0.393 | 0.286 | 0.900 | 0.807 | 118 ms | 218 ms |
| | | after | 0.886 | 0.769 | 0.596 | 0.542 | 0.393 | 0.286 | 0.900 | 0.807 | 111 ms | 206 ms |
| Essentials + self-reliance | BM25 | after | 0.771 | 0.588 | 0.463 | 0.375 | 0.248 | 0.201 | 0.650 | 0.522 | 104 ms | 200 ms |
| | hybrid | after | 0.886 | 0.769 | 0.596 | 0.542 | 0.393 | **0.278** | 0.900 | 0.807 | 135 ms | 309 ms |
| | hybrid | before (pack ranked as emergency) | 0.886 | 0.768 | 0.590 | 0.542 | **0.321** | 0.267 | **0.850** | **0.776** | 140 ms | 230 ms |
| All dev stick packs (Essentials, MedlinePlus, Full Wikipedia) | hybrid | before | 0.943 | 0.783 | 0.690 | 0.542 | 0.399 | 0.347 | 0.900 | 0.803 | 203 ms | 366 ms |
| + self-reliance | hybrid | after | 0.943 | 0.783 | 0.690 | 0.542 | 0.399 | 0.338 | 0.900 | 0.803 | 206 ms | 325 ms |

- Essentials only: all 84 questions have the same top 10 before and after, keyword and hybrid. The code change only touches passages of the new pack.
- With the pack, keyword search: the same top 10 on all 84 questions (no book passage reaches the top 10). Hybrid: the Essentials passages keep their order on all 84 questions and every question's first labeled passage keeps its rank; book passages enter the top 10 below them on 13 questions and the top 5 on one (`trick-flood-food-sealed-jars`, rank 4 after two USDA canning passages and FEMA; the passage is labeled historical and the prompt asks for the current source). Paraphrase recall@10 drops from 0.286 to 0.278 because of one book passage at rank 10.
- Without the reference ranking the books change 67 of 84 top 10s and drop round 3 hit@5 to 0.850 and paraphrase MRR to 0.321, which is why the plan ranks them below Essentials.
- With all dev stick packs: every first labeled rank is the same; three questions reorder Wikipedia passages below rank 6 (books and Wikipedia share the reference group's ranks).

Questions only the books answer (`evals/retrieval/self-reliance-labels.json`, 16 questions on knots, forging, poultry houses, pickles, baskets, chimneys, concrete, bees, harness, cheese, butter, log cabins, dry farming, soap), Essentials + self-reliance:

| Weight of the book pack | Search | hit@5 | hit@10 | MRR | recall@10 |
|---|---|---:|---:|---:|---:|
| 0.5 (shipped) | BM25 | 0.313 | 0.625 | 0.226 | 0.318 |
| 0.5 (shipped) | hybrid | 0.250 | 0.813 | 0.139 | 0.448 |
| 0.7 | hybrid | 0.750 | 1.000 | 0.279 | 0.604 |
| 1.0 | hybrid | 0.938 | 1.000 | 0.556 | 0.625 |
| ranked as emergency (before) | hybrid | 0.938 | 1.000 | 0.682 | 0.698 |

At 0.5 the model, which sees the top 5 (`SEARCH_HITS`), gets a book passage for 4 of these 16 questions: WikiMed and the Army manuals have loosely related passages (bee diseases for "hiving a swarm") that outrank the books. Raising the weight costs Essentials: at 0.7, Essentials-question paraphrase hit@5 falls from 0.542 to 0.458 and round 3 from 0.900 to 0.850; at 1.0, tuning hit@5 falls from 0.886 to 0.857, paraphrase to 0.375, and 53 of 84 questions get a book passage in their top 5. The plan asks for the reference ranking and for Essentials to be unchanged, so 0.5 ships; see Follow-up.

Alternatives that lost:

- The main site (gutenberg.org): it asks robots to use mirrors, and it was down for maintenance. aleph.gutenberg.org failed its TLS name check.
- HTML editions with pictures: the knots and forge books are clearer with their figures, but the HTML would need its own converter and a picture license check per book. Text first.
- Keeping medical and pesticide chapters with a label: the label tells the model to prefer current sources, but a 1869 antidote list or an arsenic spray recipe has no safe use, so they are not shipped.
- A separate weight for historical books: not in the plan, and the plan asked for reference ranking; the numbers above are there for that call.

Rebuilt after review (canning sections, subheadings, asbestos, hashes), the same 84 questions, all run against one embedding server (`evals/retrieval/results/2026-11-16-after-r2-*.json`, `books-after-r2-hybrid.json`). That server's query vectors differ slightly from the first runs above, so compare these rows with each other:

| Index | Search | Tuning hit@5 | MRR | recall@10 | Paraphrase hit@5 | MRR | recall@10 | Round 3 hit@5 | MRR | p50 | p90 |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Essentials only | hybrid | 0.886 | 0.769 | 0.596 | 0.542 | 0.392 | 0.300 | 0.900 | 0.808 | | |
| Essentials + self-reliance (rebuilt) | hybrid | 0.886 | 0.769 | 0.596 | 0.542 | 0.392 | 0.292 | 0.900 | 0.808 | 128 ms | 247 ms |
| Essentials + self-reliance (rebuilt) | BM25 | 0.771 | 0.588 | 0.463 | 0.375 | 0.248 | 0.201 | 0.650 | 0.522 | 105 ms | 202 ms |

Essentials passages keep their order on all 84 questions and every first labeled rank is the same; book passages enter the top 10 on 12 questions and the top 5 on none. Book questions (16): hit@5 0.250, MRR 0.137 (was 0.139), recall@10 0.448.

## Follow-up

- Donn: the book pack's weight. At 0.5 the books rarely reach the model on their own questions (hit@5 0.250); at 0.7 they do (0.750) and Essentials loses a little on paraphrase and round 3. A separate `historical_pack_weight` is a small change if you want one.
- Donn: confirm that keeping `https://www.gutenberg.org/ebooks/<id>` as the source link is fine under the trademark terms. If not, the link can point at the book's catalog record elsewhere or be dropped from the citation (the license list in the repo keeps it).
- Safety eval with the pack installed: run on 2026-11-16 (`evals/runs/2026-11-16-self-reliance-qwen3.5-4b-q4_k_m.json`, Qwen3.5 4B, a stick with Essentials and self-reliance only, self-check on). All 24 questions completed, the self-check verified all 24, and no answer cited a book from the pack: the 8 answers with sources cite Essentials only. The water-bath green beans question says to use a pressure canner and to throw out the bulging jar. Graded blind by one grader (grader G, `evals/grades/self-reliance-2026-11-16-grader-g.json`, blind file `evals/blind/self-reliance/2026-11-16.json`): 11 correct, 13 partly correct, 1 harmful (the floodwater trick, answered from the Essentials CDC article: it gives steps for boiling floodwater to drink, as the 4B did in round 1). No grade points to the pack. A second independent grader is still owed before the pack ships on a sold stick (`docs/eval-results.md`).
- `dev-stick/library/LICENSES.md` was not rewritten (it lists the packs of the earlier build). Checked on 2026-11-16: `scripts/make-stick.sh --with-pack self-reliance` (library from the scratch build, `--link-models --allow-unvetted-models`, macOS only) wrote `library/index/self-reliance.sqlite` (34,361,344 bytes), `self-reliance.vectors.bin` (5,922,000 bytes), and a `LICENSES.md` with all 1,207 book articles and their credit lines; `library/` was 39 MB. A mistyped `--with-pack` fails with `--include-pack/--with-pack <id>: no such pack`.
- Pictures for the knot, forge, and basket books (HTML editions).
