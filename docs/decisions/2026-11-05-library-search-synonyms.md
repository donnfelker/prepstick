# Search synonyms and word-form matching

- Date: 2026-11-05
- Status: accepted

## Decision

`crates/library/data/synonyms.txt` (compiled in) holds sets of equivalent phrases, one set per line. When a query contains one phrase of a set (as consecutive words, word forms allowed), the FTS5 MATCH expression also gets the other phrases as exact phrases and their words as OR terms (at most 16 extra words). Ranking coverage now counts concepts instead of words: each synonym set the query hit is one concept, found when a passage holds all the words of any one of its phrases; every other query word is its own concept.

Coverage also matches word forms through a rough stem (one ending of "ing", "ed", "es", or "s", then a final "e"), so "beans" matches "bean" and "collapsed" matches "collapses". FTS5 already matched these through the porter tokenizer; only the coverage score missed them. Common contractions typed without an apostrophe ("dont", "isnt", "cant") are stopwords.

The file's scope comment: brand names to generic names, everyday words to the words official sources use, abbreviations, spelling variants; true equivalents only. The 2026-11-05 list: tylenol / acetaminophen / paracetamol; advil / motrin / ibuprofen; aleve / naproxen; benadryl / diphenhydramine; epipen / epinephrine auto injector / epinephrine autoinjector; narcan / naloxone; pepto bismol / bismuth subsalicylate; cpr / cardiopulmonary resuscitation; hands only cpr / compression only cpr; aed / automated external defibrillator; heimlich / abdominal thrusts; heart attack / myocardial infarction; heat stroke / heatstroke / sunstroke; snake bite / snakebite / snake bit / bitten by a snake; nosebleed / nose bleed; poison control / poison help / poison center; throw up / vomit; green beans / snap beans / string beans / wax beans; water bath canner / boiling water canner / boiling water bath; floodwater / flood water; kid / child; baby / infant.

## Why

The safety eval's 4B model searched "green beans home canning" and got USDA's pickled and poultry guides; USDA Guide 4 calls them "Beans, Snap and Italian" and says "boiling-water canner", not "water bath". Before the change "advil dose" returned only WikiMed and "childrens tylenol dose 3 year old" returned vaccine schedules; after it they return the FDA labels. A list in one data file is easy to review and keeps the rule visible.

Left out on purpose: generator and carbon monoxide. They are related, not the same thing, and generator queries already find the carbon monoxide pages. Chunking was checked as a cause and is not one: the chunker already keeps a heading with the passage under it, and the "Beans, Snap and Italian" passage starts with its heading.

Alternatives that lost: a stemming library (a new dependency for a ranking score; FTS5 already stems), and query rewriting by the model (small models do not do it reliably).
