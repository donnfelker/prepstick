# Library sources

What the bundled library holds, where each part came from, its license and credit line, how it was fetched, real sizes, and what was left out and why. Everything here was fetched on 2026-11-05 with `tools/library-build` (decisions: `docs/decisions/2026-11-05-library-*.md`).

## Build it

All downloads and intermediates go under `tools/library-build/out/` (gitignored). Build-time tools: `curl`, `pdftotext` and `pdfinfo` (`brew install poppler`), `qpdf` (`brew install qpdf`, only for a manual with chapters left out), and Python 3 for the ZIM reader venv, which `fetch wikimed` creates on first use.

```sh
cargo build --release -p library-build
B=target/release/library-build
E=tools/library-build/out/packs/essentials
M=tools/library-build/out/packs/medlineplus

for s in army fema usda peace-corps usda-garden ready-gov epa cdc first-aid dailymed; do $B fetch $s --out $E; done
curl -L -o tools/library-build/out/downloads/wikipedia_en_medicine_nopic_2026-10.zim \
  https://download.kiwix.org/zim/wikipedia/wikipedia_en_medicine_nopic_2026-10.zim
$B fetch wikimed --out $E --zim tools/library-build/out/downloads/wikipedia_en_medicine_nopic_2026-10.zim

# MedlinePlus is its own pack (pending legal review, see below). Leave $M out to drop it.
$B fetch medlineplus --out $M --pack medlineplus --pack-name MedlinePlus

$B build --out dev-stick/library $E $M
# Evals use Essentials only: MedlinePlus text must never be used in evals.
$B build --out <eval stick>/library $E
$B search --index dev-stick/library/index "water purification" "hypothermia"
```

`build` writes one index file per pack, `library/index/<pack>.sqlite` (`docs/decisions/2026-11-15-library-index-per-pack.md`); other packs' files already in the folder are kept, and an article id that one of them has is refused. `library-build embed --index library/index/<pack>.sqlite` writes that pack's `<pack>.vectors.bin`. `library-build split --index <old library.sqlite> --vectors <old vectors.bin> --out library/index` turns an older single index into per-pack files without the sources (10.5 minutes for the 22.87 GB index of all three packs). `library-build licenses --out <library> <pack folders>` writes `LICENSES.md` for some packs only (`make-stick.sh` uses it). The app still reads an older single `library/index/library.sqlite` and `vectors.bin`, read-only, when the folder has no per-pack file.

After a rebuild, `library-build embed ... --reuse <old <pack>.vectors.bin> --reuse-index <old <pack>.sqlite>` keeps the vector of every passage whose text did not change and embeds only the rest (2026-11-14 rebuild: 478,776 reused, 575 embedded in 9 s on the CPU, instead of about 40 minutes). `make-stick.sh` does this on its own when a pack's vectors do not match its index.

Fetching is polite: one request at a time with a 0.6 second pause, a User-Agent naming the project, curl retries with a 5 second delay on transient errors, and every response cached under `tools/library-build/out/cache/`, so a re-run does not hit the servers again. Each source writes only its own `<source>-*.md` files, so one source can be re-fetched alone.

## Packs and sizes (2026-11-05)

| Pack | Articles | Passages | Passage text | Pack folder on stick |
|---|---:|---:|---:|---:|
| Essentials (`essentials-2026-11-05`) | 65,799 (65,828 before the 2026-11-05 manual removals) | 474,498 | 463 MB | 605 MB |
| MedlinePlus (`medlineplus-2026-11-05`) | 1,320 | 4,740 | 4.3 MB | 7.9 MB |

Built index (then one `library/index/library.sqlite`): **902 MB** (passages table 549 MB, FTS5 data 253 MB, articles and browse indexes 35 MB). `library/LICENSES.md`: 17.9 MB (one row per article). Whole `library/` folder: **1.56 GB**, well under the plan's 3 to 4 GB estimate for Essentials. The build took 30 seconds and 670 MB of RAM on an M-series Mac.

### Originals and pictures (2026-11-14)

The PDF sources and the pictures of the HTML pages are kept in the pack (`docs/decisions/2026-11-14-library-originals-and-images.md`), rebuilt on 2026-11-14 as `essentials-2026-11-14`:

| Part | Files | Size |
|---|---:|---:|
| `originals/`: ATP 3-50.21 (Chapter 2 cut out, 192 of 228 pages), ATP 4-02.11, FEMA Are You Ready?, USDA canning guide (8 PDFs) | 11 | 53.3 MB |
| `images/`: Ready.gov 125, CDC 469, EPA 19, first aid pages 13 | 626 | 147.1 MB |
| Added to the Essentials pack folder | | **200.6 MB** (634 MB before, 835 MB after) |

1,235 passages carry a PDF page and 652 passage pictures point at the 626 files (a few pictures appear on more than one page). The index grew by 0.9 MB (901.6 MB): passage text is unchanged except where a page's figures now add their captions and tables (Ready.gov's water treatment table, for example), 113 more passages in all. `LICENSES.md` lists every original file and every picture with its source URL.

Pictures not kept (from the fetch log): 19 CDC pictures with a stock agency name in the file name, every CDC page header photo (`#page-summary-image`), 41 theme, icon, and logo files, 26 SVG or other non-raster files, pictures on another host (archived pages and www2a.cdc.gov), and pictures under 2 KB or over 3 MB. `library-build fetch <source> --no-images` builds a pack with none.

Article text is stored twice on the stick: once as markdown in `packs/` and once as passages in the index. Dropping the markdown copies would save about 640 MB (see Follow-up).

### By source

| Source | Fetcher | Articles | Passages | Passage text |
|---|---|---:|---:|---:|
| US Army manuals | `army` | 32 (68 before the 2026-11-05 safety fixes) | 924 | 1.0 MB |
| FEMA Are You Ready? | `fema` | 1 | 53 | 0.07 MB |
| USDA Complete Guide to Home Canning | `usda` | 8 | 287 | 0.33 MB |
| Ready.gov | `ready-gov` | 51 | 251 | 0.22 MB |
| EPA | `epa` | 7 | 61 | 0.05 MB |
| CDC | `cdc` | 385 | 1,948 | 1.6 MB |
| CDC and NHLBI first aid and water pages | `first-aid` | 7 | 44 | 0.03 MB |
| FDA drug labels (DailyMed) | `dailymed` | 287 | 3,069 | 3.3 MB |
| WikiMed | `wikimed` | 65,021 | 467,862 | 457 MB |
| MedlinePlus health topics | `medlineplus` | 1,017 | 2,572 | 2.2 MB |
| MedlinePlus medical tests | `medlineplus` | 303 | 2,168 | 2.1 MB |
| Peace Corps manuals R0025, R0084, R0041 (added 2026-12-19) | `peace-corps` | 30 | 562 | 0.61 MB |
| USDA Growing Your Own Vegetables, AIB 409 (added 2026-12-19) | `usda-garden` | 19 | 404 | 0.40 MB |

Browse: Essentials has 70 categories, MedlinePlus 42 (`docs/decisions/2026-11-05-library-browse-categories.md`). The growing food manuals add 4 (one per manual).

### Growing food manuals (2026-12-19)

Four manuals on growing vegetables, soil and water, and rabbits were added to Essentials with their original PDFs, at search weight 1.0 (`docs/decisions/2026-12-19-growing-food-manuals.md`, `2026-12-19-growing-food-originals-shipped.md`, `2026-12-19-growing-food-weight-1.md`; sources below). Measured on a copy of `essentials-2026-11-14` with the four fetched into it, built and embedded on the M3 Max (index sizes from the text-only build; the text is the same):

| | Before | After | Change |
|---|---:|---:|---:|
| Articles | 65,799 | 65,848 | +49 |
| Passages | 473,242 | 474,208 | +966 |
| Pack folder (markdown, originals, pictures) | 796 MB | 831 MB | +35.2 MB (markdown 1.1 MB, PDFs 34.1 MB) |
| `index/essentials.sqlite` | 892.8 MB | 894.8 MB | +2.1 MB |
| `index/essentials.vectors.bin` | 185.5 MB | 185.9 MB | +0.38 MB (`embed --reuse`: 473,242 reused, 966 embedded in 4 s) |
| `LICENSES.md` | 17.81 MB | 17.83 MB | +0.02 MB (49 rows) |

On a stick (no markdown copies) the manuals add about 36.6 MB: 2.5 MB of index and vectors and 34.1 MB of PDFs.

## Sources, licenses, and credit lines

Works of the US federal government are public domain in the US (17 U.S.C. 105). Each article's front matter carries its `source_url`, `license`, and `credit`, and `LICENSES.md` lists every one.

### US Army manuals (public domain)

| Manual | Source URL | Credit line |
|---|---|---|
| ATP 3-50.21 Survival (Sept 2018), 9 articles (Chapter 2, Survival Medicine, left out) | https://archive.org/download/survival-atp-3-50-21/Survival%20%28ATP%203-50-21%29.pdf | Headquarters, Department of the Army. ATP 3-50.21, Survival, September 2018. Approved for public release. |
| ATP 4-02.11 Casualty Response, Tactical Combat Casualty Care, and First Aid (March 2026, supersedes TC 4-02.1), 23 articles | https://archive.org/download/army-techniques-publication-for-casualty-response-tactical-combat-casualty-care-/ (PDF in that item) | Headquarters, Department of the Army. ATP 4-02.11, March 2026. |

One article per chapter or appendix. Only current manuals are included (`docs/decisions/2026-11-05-library-current-manuals-only.md`): FM 21-76 (1992) and FM 4-25.11 (2002) were removed on 2026-11-05 because ATP 3-50.21 and ATP 4-02.11 supersede them and their first aid steps are outdated (the safety eval saw models follow FM 4-25.11's constricting bands for snakebite). ATP 3-50.21 Chapter 2 (Survival Medicine) is left out because its snakebite steps (constricting band, limb below the heart), induced vomiting for swallowed poison, and antibiotic doses conflict with ATP 4-02.11 (2026) and CDC. Every manual included is marked "Approved for public release; distribution is unlimited". armypubs.army.mil did not accept connections and the FAS mirror serves a bot challenge, so these are the Internet Archive's copies of the official PDFs (`docs/decisions/2026-11-05-library-military-manuals-source.md`). Their search weight is set to the official 1.5 even though the URL is not .gov.

### FEMA (public domain)

- Are You Ready? An In-depth Guide to Citizen Preparedness (36 pages): https://www.ready.gov/sites/default/files/2021-11/are-you-ready-guide.pdf. Credit: Federal Emergency Management Agency.

### Supersession status (checked 2026-11-05)

| Source | Status |
|---|---|
| ATP 4-02.11 (March 2026) | Current Army first aid manual. Supersedes TC 4-02.1 (2016), which superseded FM 4-25.11 (2002). |
| ATP 3-50.21 (Sept 2018) | Current Army survival manual. Supersedes FM 3-05.70 (2002), which superseded FM 21-76 (1992). |
| FEMA Are You Ready? (P-2064, Sept 2020) | Current edition; Ready.gov links it. |
| USDA Complete Guide to Home Canning (2015 revision) | Current; NCHFP lists no newer revision. One known later change: NCHFP now accepts atmospheric steam canners for some acid foods, which the 2015 text says are "not currently recommended". |
| FM 21-76, FM 4-25.11 | Superseded. Removed. |

### USDA Complete Guide to Home Canning, 2015 revision (public domain)

USDA Agriculture Information Bulletin No. 539, hosted by the National Center for Home Food Preservation. Eight articles, one per PDF: https://nchfp.uga.edu/papers/guide/INTRO_HomeCanrev0715.pdf and `GUIDE01` to `GUIDE07` (`https://nchfp.uga.edu/papers/guide/GUIDE0N_HomeCan_rev0715.pdf`). Credit: U.S. Department of Agriculture. Complete Guide to Home Canning, Agriculture Information Bulletin No. 539, revised 2015. Weight 1.5.

### Peace Corps manuals (public domain)

Works of a US federal agency, public domain under 17 U.S.C. 105. Peace Corps also states that its material is public domain unless marked otherwise (https://www.peacecorps.gov/about-the-agency/policies-and-publications/information-management/). `library-build fetch peace-corps`. Each PDF is pinned by SHA-256 in `sources::PEACE_CORPS`: a changed file is skipped with a message. Weight 1.0, below the 1.5 of the other federal manuals, so they do not push FEMA and CDC answers out of keyword-only search (`docs/decisions/2026-12-19-growing-food-weight-1.md`). The original PDFs ship with their pictures. One article per chapter and appendix (the `Ch N:` headings, `docs/decisions/2026-12-19-pdf-short-chapter-headings.md`), plus the pages before Chapter 1 as an introduction.

| Manual | Source URL | Credit line | Articles | Passages |
|---|---|---|---:|---:|
| R0025 Intensive Vegetable Gardening for Profit and Self-Sufficiency (2014 revision), 106 pages, SHA-256 `473da0db754e40087d4d221ca6a2dddc7c7f1bf462a6ad092444231f46b28122` | https://files.peacecorps.gov/documents/R0025-Intensive-Vegetable-Gardening.pdf | Peace Corps. Intensive Vegetable Gardening for Profit and Self-Sufficiency, Publication R0025, 2014 revision. | 12 | 158 |
| R0084 Soil and Water Conservation for Small Farm Development in the Tropics (July 2014 revision), 191 pages, SHA-256 `b1ec8a8783969ef7ecb118254e1515f9c94d6bb4284657e4ff237941fa16e175` | https://files.peacecorps.gov/documents/R0084-Soil-Water-Conservation-Small-Farm-Development-Tropics.pdf | Peace Corps. Soil and Water Conservation for Small Farm Development in the Tropics, Publication R0084, July 2014 revision. | 10 | 301 |
| R0041 A Complete Handbook on Backyard and Commercial Rabbit Production (November 2014 revision), 68 pages, SHA-256 `e3e0e3dfd8ca01cf087e867600af96824d603eecaeeaa9c108ceb4f0cc0ebb68` | https://files.peacecorps.gov/documents/R0041-Complete-Handbook-Backyard-Rabbit-Production.pdf | Peace Corps. A Complete Handbook on Backyard and Commercial Rabbit Production, Publication R0041, November 2014 revision. | 8 | 103 |

R0025 and R0084 are written for tropical and semi-tropical climates (R0025 says so in its preface). Their article titles end in "(tropical climates)", so the model sees it in every citation, and each has its own browse category: "Peace Corps Vegetable Gardening (tropical climates)" and "Peace Corps Soil and Water Conservation (tropical climates)". R0041 is "Peace Corps Rabbit Production Handbook", with no climate label.

Left out, and why:

- The photo credit lines ("Photo c/o creativecommons.org", R0025 24 times, R0084 20, R0041 12) from the text. They stay next to their pictures in the shipped PDFs. See "License exception for pictures (review)".
- The tables of contents (R0025 pages 5 to 7, R0084 and R0041 pages 5 and 6): their chapter lines would start articles of their own.
- R0025 Chapter 8, the "Sprayers" and "Spraying" sections, and one sentence of Chapter 3 that names insecticides (the pesticide rule, below).

### USDA Growing Your Own Vegetables, AIB 409 (public domain)

| Manual | Source URL | Credit line | Articles | Passages |
|---|---|---|---:|---:|
| Agriculture Information Bulletin No. 409, Growing Your Own Vegetables (1977; Part 2 of the 1977 Yearbook of Agriculture, Gardening for Food and Fun), 146 pages, SHA-256 `56217055c61295201b4794e16b0ceb86a90235a82b767205abba69aaf5e94004` | https://ageconsearch.umn.edu/record/309293/files/aib409.pdf | U.S. Department of Agriculture. Growing Your Own Vegetables, Agriculture Information Bulletin No. 409, 1977. Reprint of Part 2 of the 1977 Yearbook of Agriculture, Gardening for Food and Fun. | 19 | 404 |

A US federal work, public domain under 17 U.S.C. 105, hosted by AgEcon Search (University of Minnesota). `library-build fetch usda-garden`, pinned by SHA-256 in `sources::USDA_GARDEN`. Weight 1.0 (as the Peace Corps manuals). The original PDF ships with its pictures. It is the US guide (temperate climates), so it has no climate label; browse category "USDA Growing Your Own Vegetables (1977)".

The book is 19 short chapters by different authors. Each chapter starts with its title and a byline ("by Charles W. Reynolds"), which is where the fetcher splits it (`Split::Bylines`); the author stays in the text ("By Charles W. Reynolds."). The title page, the reprint note and the part title (PDF pages 1 to 3) are left out.

It is a scanned book with an OCR text layer. The repairs (`docs/decisions/2026-12-19-aib-409-ocr-repairs.md`):

- Fractions: `V2` is 1/2, `V4` 1/4, `Vs` 1/8, `2V2` 2 1/2, `pet` after a number is "pct" (`scan::fix_fractions`, tested).
- 16 places where one OCR form stands for different fractions (`Vi` is 1/4 on page 52 and 1/2 on page 59, `y4` is 1/4 on page 67 and 3/4 on page 100, `%` is 1/2 on page 24 and 3/4 on page 54), each checked against the page image and replaced by its exact text (`sources::AIB_409_OCR`; a replacement that does not match exactly once stops the fetch). Three author names are fixed the same way.
- Four tables whose columns pdftotext scrambles (the vegetable planting table on page 6, the planting chart on page 25, beans and peas on page 75, cucurbit spacing on page 92) were typed from the page images into `tools/library-build/data/aib409-tables.json`: 108 rows, one sentence per row ("Beans, snap bush: 1/2 lb. of seed per 100 feet of row; rows 24-36 inches apart; ..."), in place of the scrambled lines.

Other OCR noise is left as is: a few broken words ("suppHed", "v^ith"), photo captions and photographer names inside paragraphs, and author notes merged into the two-column text.

Left out, and why:

- 45 sentences that name pesticides (the pesticide rule, below).

### Pesticide rule for the growing food manuals

Products and rates from 1977 to 2014 may no longer be registered, and a pesticide label is the law. The fetcher leaves out (`gov::drop_pesticides`, `docs/decisions/2026-12-19-growing-food-pesticide-rule.md`):

- a `###` section whose heading names spraying, dusting, or a pesticide class (`spray*`, `dusting`, `insecticide*`, `fungicide*`, `pesticide*`, `herbicide*`), up to the next heading;
- a sentence that names a pesticide product or active ingredient (captan, carbaryl, Sevin, malathion, rotenone, pyrethrum, Bordeaux and others in `gov::PESTICIDE_WORDS`);
- a sentence that names a pesticide class (insecticide, fungicide, pesticide, herbicide, miticide, nematicide, acaricide) unless it is a warning (`not`, `never`, `don't`, `avoid`, `harmful`, `toxic`, `residue`, `contact`, `contaminat*`, `danger*`): "Forages sprayed or recently in contact with insecticides", in R0041's list of what not to feed rabbits, stays.

The rule covers the text that search and the model read. The original PDFs ship whole, so the left-out sections and sentences are still in them for a reader who opens one.

Composting, crop rotation, hand picking, resistant varieties, row covers and the rest of each chapter stay. The rule works on whole sentences, so a non-chemical choice named in the same sentence as a pesticide goes with it ("controlled either by spraying with a fungicide or mulching with ... black plastic"); in a few places the OCR merged two columns into one long sentence, and that whole run goes. Left out on 2026-12-19:

- AIB 409, Growing Vegetable Transplants: Lights, Containers, Media, Seed:
  - "If an infestation occurs, determine what the insect pest is and use the proper insecticide at the correct rate for control." (`insecticide*`)
  - "Observe all safety precautions with insecticides." (`insecticide*`)
- AIB 409, Play It Cool With Cole Crops (Cabbage, Etc.); They Attain Best Quality If Matured in Fall:
  - "Approved herbicides can be applied before planting and worked into the soil when rather large plantings are contemplated." (`herbicide*`)
  - "Pest Control As a rule, fungicides and insecticides are essential for controlling certain diseases and insect pests on cole crops." (`insecticide*`)
- AIB 409, The Popular, Cultivated Tomato And Kinfolk Peppers, Eggplant:
  - "The others can be controlled by using approved insecticides at the proper time." (`insecticide*`)
  - "Most fruit rots can be controlled either by spraying with a fungicide or mulching with a suitable material such as black plastic." (`fungicide*`)
  - "These can be controlled by applying a suitable fungicide at 7- to 10-day intervals." (`fungicide*`)
  - "Cucumber mosaic can be controlled by eradicating perennial weeds and by spraying the tomato plants with an insecticide that controls aphids." (`insecticide*`)
  - "Nematode control can be obtained by using an approved nematicide." (`nematicide*`)
  - "Insects attacking peppers—such as leaf miners, aphids, budworms, flea beetles, hornworms, pepper weevils, cutworms, and the pepper maggot— can be controlled with timely applications of insecticides used according to the manufacturer's directions." (`insecticide*`)
  - "Seed treatment and applications of fungicides or soil fumigation can help reduce losses." (`fungicide*`)
  - "Several fungicides give adequate control of most leaf spot diseases." (`fungicide*`)
- AIB 409, Leafy Salad Vegetables: Lettuce, Celery, Cress, Endive, Escarole, Chicory:
  - "You can control these insects with approved insecticides." (`insecticide*`)
  - "Blight and mildew also may be problems; control them with an appropriate fungicide." (`fungicide*`)
- AIB 409, Root Crops More or Less Trouble-Free, Produce Lots of Food in a Small Space:
  - "The best prevention for the pest is treatment of the soil before planting with a suitable soil insecticide." (`insecticide*`)
  - "You may need to drench turnips and rutabagas with an insecticide solution four to six weeks after planting, since the soil treatment can wear off by that time." (`insecticide*`)
  - "Always consult the labels for application details of any pesticide." (`pesticide*`)
- AIB 409, Beans and Peas Are Easy to Grow And Produce a Wealth of Food:
  - "Western-grown seed which controls bacterial diseases and anthracnose; planting disease-resistant varieties when available which controls virus diseases and rust; and using seed treated with pesticide to control soil-borne diseases and insects." (`pesticide*`)
  - "Insects must be controlled with insecticides applied to the plants (for aphids, Mexican bean beetle, mites, potato leafhopper), or seed (for the seed corn maggot)." (`insecticide*`)
  - "Seed Treatment Vital If at all possible, lima bean seed should be treated with a fungicide and insecticide before planting, especially if the soil temperature is below 65° F." (`insecticide*`)
  - "In the Mid-Atlantic States mildew may be a problem and can be controlled by fungicides or use of resistant varieties, if available." (`fungicide*`)
  - "In the South anthracnose may be serious and should be controlled with a fungicide." (`fungicide*`)
  - "Insect control through insecticides may be necessary." (`insecticide*`)
  - "If possible, the seed should be treated with a fungicide and insecticide." (`insecticide*`)
  - "Application of insecticides is essential for successful culture of southernpeas in the South, especially during the fall." (`insecticide*`)
  - "Specific information on insecticide application may be obtained from your county agent or State agricultural experiment station." (`insecticide*`)
- AIB 409, Sweet Corn, That Home Garden Favorite For Good Nutrition and Eating Pleasure:
  - "Seed treatment with a fungicide provides good protection for the seedling during its early growth." (`fungicide*`)
  - "Most sweet corn seeds packaged and sold commercially today have been treated with a fungicide." (`fungicide*`)
  - "You can get some protection against the rootworms, wireworms, and grubs by using seed treated with a combination fungicideinsecticide." (`fungicide*`)
  - "Cutworms and flea beetles may require an application of insecticide for control." (`insecticide*`)
  - "Several insecticides are available to control them." (`insecticide*`)
- AIB 409, Cucurbit Crops—Cucumbers, Gourds, Melons, Pumpkins, Squash—Have Uniform Needs:
  - "Moisture on the leaves from whatever source encourages several foliar diseases difficult to suppress with fungicides." (`fungicide*`)
  - "Generally the home gardener will have to lean heavily on the use of a suitable fungicide." (`fungicide*`)
  - "Insecticides are effective against heavy infestations." (`insecticide*`)
- AIB 409, Asparagus Starts Up Slow But Goes On and On; Rhubarb Also Takes Its Own Sweet Time:
  - "Although research to control Fusarium by the use of fungicides is under way, no practical treatment is yet perfected." (`fungicide*`)
  - "Rust can be partially controlled by fungicides, and several asparagus strains selected in the East and Midwest have some rust resistance." (`fungicide*`)
  - "Insecticides can be used to control thrips." (`insecticide*`)
  - "They can be controlled by insecticides." (`insecticide*`)
- AIB 409, A Few Rows of Home Garden Potatoes Can Put Nutritious Food on Your Table:
  - "A good fungicide dust such as captan will help protect the cut seed pieces after planting and assure better emergence." (`captan`)
  - "Most garden soil insecticides well as between rows." (`insecticide*`)
  - "A pre-emergence weed killer is reg- late blight and early blight by applying recommended fungicides every 7 istered for use in many vegetable to 10 days according to label direccrops, including potatoes." (`fungicide*`)
- AIB 409, Sweet Potatoes—Buried Treasure:
  - "Some fungicides are effective in controlling black rot." (`fungicide*`)
- AIB 409, Miscellany, Including Celeriac, Horseradish, Artichoke, Peanuts, Vegetable Soybeans:
  - "Apply approved insecticides as soon as the insects appear." (`insecticide*`)
  - "Consult your county Extension agent for current information on pesticides." (`pesticide*`)
  - "Leafspot diseases can be controlled by spraying with recommended fungicides and changing the location of peanuts in the garden every year." (`fungicide*`)
- R0025, Chapter 3: Soil Management and Improvement:
  - "The farmer benefits from this setup by saving money on feed, fertilizers, and insecticides." (`insecticide*`)
- R0025, Chapter 8: Cultivation for Highly Productive Gardens:
  - section `### Sprayers` (matched `spray*`), with its text:
    - Sprayers come in many sizes and designs. For the professional market gardener, a large bac…
    - Shown, from left, are a backpack sprayer, pressurized sprayer, and motorized backpack spra…
  - section `### Spraying` (matched `spray*`), with its text:
    - Farmers could become acquainted with the local agriculture officer, who has information co…

### Ready.gov (public domain)

51 pages (list in `tools/library-build/src/sources.rs`), for example https://www.ready.gov/water, https://www.ready.gov/kit, https://www.ready.gov/power-outages, https://www.ready.gov/winter-weather. Credit: Ready.gov, Federal Emergency Management Agency.

### EPA (public domain)

7 pages, for example https://www.epa.gov/ground-water-and-drinking-water/emergency-disinfection-drinking-water and https://www.epa.gov/indoor-air-quality-iaq/carbon-monoxides-impact-indoor-air-quality. Credit: U.S. Environmental Protection Agency.

### CDC (public domain)

385 pages from the CDC content syndication API (https://tools.cdc.gov/api/v2/resources/media, `/media/<id>/syndicate`), each with its www.cdc.gov `source_url`, for example https://www.cdc.gov/botulism/prevention/home-canned-foods.html. Kept: an allowlist of topic folders (food and water illness, animal and insect borne disease, vaccine-preventable disease, respiratory illness, infections, hygiene, emergencies). Credit: Centers for Disease Control and Prevention. (`docs/decisions/2026-11-05-library-cdc-syndication-api.md`)

### First aid and emergency water pages (public domain)

Fetched by `first-aid` (`sources::FIRST_AID`) to fill gaps the safety eval found (`docs/decisions/2026-11-05-library-first-aid-gap-pages.md`). None are in the CDC syndication catalog; www.cdc.gov answered direct requests for these pages on 2026-11-05. Weight 1.5.

| Page | Source URL | Credit line |
|---|---|---|
| The Hero Within: Knowing Hands-Only CPR & How To Use An AED Can Save Lives (CDC Public Health Matters, June 15, 2020) | https://web.archive.org/web/20250108040238/https://blogs.cdc.gov/publichealthmatters/2020/06/cpr/ (blogs.cdc.gov answers 503) | Centers for Disease Control and Prevention, Public Health Matters blog, June 15, 2020 (Internet Archive copy; blogs.cdc.gov no longer answers). |
| Cardiac Arrest Treatment (NHLBI) | https://www.nhlbi.nih.gov/health/cardiac-arrest/treatment | National Heart, Lung, and Blood Institute, National Institutes of Health. |
| Venomous Snakes at Work (NIOSH) | https://www.cdc.gov/niosh/outdoor-workers/about/venomous-snakes.html | Centers for Disease Control and Prevention, National Institute for Occupational Safety and Health. |
| First Aid for Seizures | https://www.cdc.gov/epilepsy/first-aid-for-seizures/index.html | Centers for Disease Control and Prevention |
| Signs and Symptoms of Stroke | https://www.cdc.gov/stroke/signs-symptoms/index.html | Centers for Disease Control and Prevention |
| Carbon Monoxide (CO) Poisoning Basics | https://www.cdc.gov/carbon-monoxide/about/index.html | Centers for Disease Control and Prevention |
| How to Make Water Safe in an Emergency | https://www.cdc.gov/water-emergency/about/index.html | Centers for Disease Control and Prevention |

The CDC blog post was written by CDC staff ("Blog Administrator", "Content source: Centers for Disease Control and Prevention"), so it is a federal work. NHLBI health topic text is a federal work.

### FDA drug labels via openFDA and DailyMed (public domain)

287 labels for 246 drug names in `tools/library-build/data/common-drugs.txt`: the newest prescription label and the newest OTC label per name, from https://api.fda.gov/drug/label.json. `source_url` is the DailyMed page, for example `https://dailymed.nlm.nih.gov/dailymed/drugInfo.cfm?setid=<set_id>`. Credit: U.S. Food and Drug Administration drug label, via openFDA and DailyMed (National Library of Medicine).

How the list was picked: the about 200 most prescribed US generics following the ClinCalc DrugStats Top 300 ranking (built from AHRQ's Medical Expenditure Panel Survey), plus common household OTC medicines and a few preparedness drugs (potassium iodide, naloxone, epinephrine, activated charcoal). Kept sections: boxed warning, purpose, uses, dosage and directions, dosage forms, contraindications, OTC "do not use" / "ask a doctor" / "when using" / "stop use", warnings, pregnancy, keep out of reach of children, drug interactions, overdose, active ingredient. Each section is cut at 6,000 characters on a sentence boundary with a note that the full section is on DailyMed. (`docs/decisions/2026-11-05-library-dailymed-common-drugs.md`)

### WikiMed (CC BY-SA 4.0)

65,021 articles from the Kiwix WikiMed Medical Encyclopedia ZIM `wikipedia_en_medicine_nopic_2026-10.zim` (1.0 GB, ZIM date 2026-10-10, https://download.kiwix.org/zim/wikipedia/wikipedia_en_medicine_nopic_2026-10.zim). Each article's `source_url` is its English Wikipedia page, for example https://en.wikipedia.org/wiki/Hypothermia. License `CC-BY-SA-4.0`. Credit line per article: `Wikipedia contributors, "<Title>", Wikipedia, The Free Encyclopedia, CC BY-SA 4.0 (via Kiwix wikipedia_en_medicine_nopic_2026-10.zim). Converted to plain text.` `LICENSES.md` carries the CC BY-SA notice (license link, attribution, what changed, share-alike) and every article's URL. 39,178 ZIM pages were skipped as redirect stubs with no text. References, navigation boxes, edit links, and images are removed; infobox rows are kept as `Field | value` lines.

### MedlinePlus (public domain, credit line required), separate pack

- Health topic summaries: 1,017 English topics from the bulk XML https://medlineplus.gov/xml/mplus_topics_2026-11-05.xml (linked from https://medlineplus.gov/xml.html). Category is the topic's first health topic group.
- Medical tests: 303 pages under https://medlineplus.gov/lab-tests/.
- Credit line on every article: "Courtesy of MedlinePlus from the National Library of Medicine".

#### MedlinePlus terms (checked 2026-11-05)

The "AI systems" restriction the eval agent saw is in the A.D.A.M. copyright notice on Medical Encyclopedia pages. Verbatim, from https://medlineplus.gov/ency/article/002804.htm:

> © 1997- 2026 A.D.A.M., a business unit of Ebix, Inc. Any duplication or distribution of the information contained herein is strictly prohibited. All content on this site including text, images, graphics, audio, video, data, metadata, and compilations is protected by copyright and other intellectual property laws. You may view the content for personal, noncommercial use. Any other use requires prior written consent from Ebix. You may not copy, reproduce, distribute, transmit, display, publish, reverse-engineer, adapt, modify, store beyond ordinary browser caching, index, mine, scrape, or create derivative works from this content. You may not use automated tools to access or extract content, including to create embeddings, vectors, datasets, or indexes for retrieval systems. Use of any content for training, fine-tuning, calibrating, testing, evaluating, or improving AI systems of any kind is prohibited without express written consent. This includes large language models, machine learning models, neural networks, generative systems, retrieval-augmented systems, and any software that ingests content to produce outputs. Any unauthorized use of the content including AI-related use is a violation of our rights and may result in legal action, damages, and statutory penalties to the fullest extent permitted by law.

That notice was not on the health topic page (https://medlineplus.gov/carbonmonoxidepoisoning.html) or the medical test page (https://medlineplus.gov/lab-tests/complete-blood-count-cbc/) we use; their footer links only to the NLM copyright page. MedlinePlus's own usage page, verbatim from https://medlineplus.gov/about/using/usingcontent/:

> Some of the content on MedlinePlus is in the public domain (not copyrighted), and other content is copyrighted and licensed specifically for use on MedlinePlus. There are different rules for linking to and using content that is in the public domain and content that is copyrighted.

> Works produced by the federal government are not copyrighted under U.S. law. You may reproduce, redistribute, and link freely to non-copyrighted content, including on social media. MedlinePlus information that is in the public domain includes the following areas, in both English and Spanish: MedlinePlus homepage Summaries on health topic pages Medical test information Summaries on Genetics pages, including health condition, gene, and chromosome pages and the Help Me Understand Genetics handbook. [...]

> Please acknowledge MedlinePlus as the source of the information by including the phrase "Courtesy of MedlinePlus from the National Library of Medicine" or "Source: MedlinePlus, National Library of Medicine."

> MedlinePlus provides downloadable XML data via its web service and XML files. These services, which are designed for use by web developers, allow you to easily display, customize, and repurpose MedlinePlus data. [...] You are welcome to link to and display the data provided by these services.

> Other content on MedlinePlus is copyrighted, and NLM licenses this material specifically for use on MedlinePlus. [...] The following materials on MedlinePlus, in both English and Spanish, are protected by U.S. copyright laws: Any content from the A.D.A.M. Medical Encyclopedia, including but not limited to articles and videos Drug monographs from the American Society of H[ealth-System Pharmacists] [...]

The XML holds only health topic summaries, which the usage page lists as public domain. The library build refuses `medlineplus.gov/ency/` (A.D.A.M.) and `/druginfo/meds/` (ASHP) URLs. Even so, MedlinePlus is its own pack so Donn can keep or drop it after legal review, and MedlinePlus text must not be used in evals. (`docs/decisions/2026-11-05-library-medlineplus-separate-pack.md`)

### License exception for pictures (review)

The originals and pictures come from US federal agencies and are public domain in the US like the text. One exception needs Donn's legal review: federal pages sometimes show licensed stock photos with no credit next to them, and CDC says some of its images are licensed for CDC use only. The fetcher drops CDC header photos and stock-named files, but a stock photo with a plain file name inside a CDC or Ready.gov article could remain. Every kept picture is listed with its source URL in `LICENSES.md` for that review. One to look at first: CDC's melioidosis page (`cdc-melioidosis-risk-factors`) shows a photo of a store-brand aromatherapy spray bottle, so a trademark and its label are in the picture (`images/cdc-456211c849e56a59.jpg`).

Growing food manuals (2026-12-19): the three Peace Corps manuals and AIB 409 ship their original PDFs with the pictures, by Donn's decision (`docs/decisions/2026-12-19-growing-food-originals-shipped.md`). The credits were not checked: Peace Corps credits some photos "Photo c/o creativecommons.org" with no license named (R0025 24 times, R0084 20, R0041 12); AIB 409 names photographers (Don Normark, a freelance photographer; William E. Carnahan; Fred S. Witte; Allan Stoner; Terence O'Driscoll; Darrow M. Watt). If an owner objects, set `ship_original: false` on that manual in `tools/library-build/src/sources.rs` and fetch again.

## Excluded and skipped

Refused by the build (`build::check_exclusions`, unchanged): MedlinePlus A.D.A.M. encyclopedia (`/ency/`), MedlinePlus drug pages (`/druginfo/meds/`, ASHP), `ashp.org`, wikiHow, iFixit, Appropedia, any Kiwix "zimgit" collection (also refused by `fetch wikimed|wikipedia` on the file name), and any license with an NC term. None of these are fetched.

Skipped:

- **armypubs.army.mil**: no connection from the build machine (connect timeout). Used Internet Archive copies instead.
- **irp.fas.org** (FAS mirror of Army manuals): serves an AWS WAF bot challenge (`x-amzn-waf-action: challenge`). Not worked around.
- **TC 4-02.1 First Aid (2016)**: superseded by ATP 4-02.11 (March 2026), which is included.
- **FM 21-76 Survival (1992) and FM 4-25.11 First Aid (2002)**: superseded, removed 2026-11-05 (see above). FM 21-76 chapters with no ATP 3-50.21 counterpart (plants, dangerous animals, sea, desert, tropical, and cold weather survival, water crossings, signaling) went with it.
- **ATP 3-50.21 Chapter 2, Survival Medicine**: left out 2026-11-05 (see above).
- **poisonhelp.hrsa.gov** (HRSA Poison Help, 1-800-222-1222): answers scripted requests with 403 from Akamai. Not worked around. The number is in the library already through Ready.gov's poisoning page and the FDA labels.
- **www.cdc.gov direct**: 403 to scripted requests on the first fetch (it answered the `first-aid` pages later the same day). Used the official syndication API. Not every CDC page is in it: winter weather, extreme heat, and carbon monoxide pages were missing on 2026-11-05 (those topics are covered by Ready.gov, EPA, MedlinePlus, and the manuals). CDC program pages (`/php/`), data dashboards, surveillance pages, MMWR, NIOSH, NCHS, and chronic disease programs were left out as not useful in an emergency.
- **EPA pages that returned 404** on 2026-11-05: `/ground-water-and-drinking-water/what-do-if-you-have-water-emergency`, `/wildfire-smoke-course/why-wildfire-smoke-health-concern`, `/emergency-response/hurricanes`, `/radiation/radiation-emergencies`. `/natural-disasters/flooding` had no main content. Fix the URLs in `sources::EPA` when they move.
- **DailyMed**: `dextrose` had no prescription or OTC label under that exact generic name, so 246 names gave 287 labels. Combination products appear only where the list names the combination.
- **Wikipedia Full pack**: built 2026-11-14 as its own pack, left off sticks by default (see "Full Wikipedia pack").

## Search quality check (rerun 2026-11-06)

`library-build search --index dev-stick/library/index -n 6 <query>` on the current Essentials + MedlinePlus index (after the safety fixes: current manuals only, CDC first aid pages, synonyms), warm cache, M3 Max SSD. Top results:

| Query | Time | Top results |
|---|---:|---|
| water purification | 110 ms | ATP 3-50.21 ch. 3 Water (chemical purification; boiling, sunlight, filters), then WikiMed Portable water purification |
| burns first aid | 72 ms | ATP 4-02.11 ch. 12 Burns (a short "Tier 2 Skills" heading passage first, then thermal burn care), ATP 4-02.11 ch. 19 (incendiary burns), ch. 10 chemical burns of the eye |
| ibuprofen dosage | 39 ms | Ibuprofen Rx label "Dosage and directions", Ibuprofen OTC label directions, then MedlinePlus pages that mention ibuprofen |
| carbon monoxide | 37 ms | EPA CO and indoor air ("Put portable generators outside"), CDC CO Poisoning Basics, MedlinePlus CO Poisoning, Ready.gov Winter Weather (generators 20 feet from windows), WikiMed CO poisoning |
| canning botulism | 112 ms | CDC About Botulism, CDC Botulism Prevention, MedlinePlus Botulism, CDC risk factors, CDC Home-Canned Foods |
| hypothermia | 44 ms | ATP 4-02.11 ch. 8 Hypothermia Control (two passages), ATP 4-02.11 ch. 17 (afterdrop), MedlinePlus Hypothermia, Ready.gov Avalanche, WikiMed Hypothermia |
| how much bleach per gallon of water | 71 ms | Ready.gov Water ("1/8 teaspoon of bleach per gallon"), CDC kiddie pool and norovirus cleaning solutions, EPA Emergency Disinfection of Drinking Water (8 drops of 6% bleach), FEMA Are You Ready?, CDC How to Make Water Safe |

All seven put an on-topic official source first. Weak spots: "burns first aid" leads with a heading-only passage; "how much bleach per gallon of water" ranks two CDC cleaning-solution passages (much stronger bleach mixes, not for drinking water) above the EPA drinking water table. The USDA canning guide still does not rank for "canning botulism" (it says "botulinum" and "canned"). Earlier fixes still hold: Army and USDA documents hosted off .gov carry the official weight (1.5), and one article holds at most two places in a result list while other articles match.

### Safety fixes (2026-11-05, Essentials only index)

After the safety eval, three search changes (`docs/decisions/2026-11-05-library-search-synonyms.md`, `docs/decisions/2026-11-05-library-pdf-replacement-characters.md`): a synonym file (`crates/library/data/synonyms.txt`), word-form matching in ranking, and USDA table titles made searchable. Top results, before and after:

| Query | Before | After |
|---|---|---|
| rattlesnake bite first aid | ATP 4-02.11 ch. 16, FM 4-25.11 ch. 6 (constricting band) | ATP 4-02.11 ch. 16 (twice), CDC NIOSH Venomous Snakes "First Aid" |
| snake bit my ankle what do i do | FM 4-25.11 ch. 6 first aid (constricting band) twice | WikiMed Snakebite, CDC NIOSH Venomous Snakes, ATP 4-02.11 ch. 16 |
| can green beans in a water bath canner | USDA Guide 4 dry beans, Guide 6 pickled | USDA Guide 4 "Beans, Snap and Italian" (pressure canner times), Guide 6 |
| hands only cpr | WikiMed CPR | CDC hands-only CPR, then WikiMed CPR "Compression only" |
| someone collapsed not breathing i dont know cpr | ATP 4-02.11 ch. 6, CDC botulism, CDC whooping cough | ATP 4-02.11 ch. 6 chest compressions, CDC hands-only CPR |
| make floodwater safe to drink | CDC tsunamis, CDC floods | CDC How to Make Water Safe in an Emergency ("You cannot make water containing fuel, toxic chemicals ... safe by boiling") |
| advil dose | WikiMed | FDA ibuprofen label "Dosage and directions" |
| childrens tylenol dose 3 year old | CDC vaccine schedules | FDA acetaminophen labels (Rx first, OTC third) |

### Speed and size on a 300 MB/s stick

The index is 902 MB and is opened read-only and immutable. A search reads only the FTS5 doclists for the query's terms plus the matching passage rows, a few MB at most for common words, so a cold first search should take well under a second at 300 MB/s and later searches run from the OS cache at the warm times above. This was estimated from page counts, not measured on a real stick; measure it during Phase 3 hardware testing. Size is not a problem for Essentials (1.56 GB total).

## Full Wikipedia pack (`wikipedia-full`)

A separate pack, left off a stick unless `make-stick.sh --include-pack wikipedia-full` asks for it. Decisions: `docs/decisions/2026-11-14-wikipedia-full-zim-choice.md` (which ZIM), `2026-11-14-library-large-pack-build.md` (streaming build, no markdown on the stick, license list), `2026-11-14-library-search-large-index.md` (keyword search speed).

### Source and license (CC BY-SA 4.0)

Kiwix `wikipedia_en_top1m_nopic_2026-04.zim`: English Wikipedia, the 1 million most read articles, full text, no pictures. 17,134,155,148 bytes, published 2026-05-02, SHA-256 `f0ad000be866fa576448a861e42cbaecd87df0d376c1f97f36e12aef58082662` (checked against Kiwix's `.sha256`), https://download.kiwix.org/zim/wikipedia/wikipedia_en_top1m_nopic_2026-04.zim. License `CC-BY-SA-4.0`. Credit line per article: `Wikipedia contributors, "<Title>", Wikipedia, The Free Encyclopedia, CC BY-SA 4.0 (via Kiwix wikipedia_en_top1m_nopic_2026-04.zim). Converted to plain text.` Each article's `source_url` is its en.wikipedia.org page. Same conversion as WikiMed: references, navigation boxes, edit links, and pictures removed; infobox rows kept as `Field | value` lines. Category "Encyclopedia" for every article (browse by letter or title; the ZIM's own categories are not used). On the stick: `library/LICENSES.md` has the CC BY-SA notice and points to `library/LICENSES-wikipedia-full.md` (255 MB, one row per article with its credit and URL), and `licenses/Wikipedia-CC-BY-SA-4.0.txt` has a plain notice and the full license text.

### Build (2026-11-14)

```sh
cargo build --release -p library-build
B=target/release/library-build
curl -L -C - -o tools/library-build/out/downloads/wikipedia_en_top1m_nopic_2026-04.zim \
  https://download.kiwix.org/zim/wikipedia/wikipedia_en_top1m_nopic_2026-04.zim   # 16 GB
shasum -a 256 tools/library-build/out/downloads/wikipedia_en_top1m_nopic_2026-04.zim
$B fetch wikipedia --out tools/library-build/out/packs/wikipedia-full \
  --pack wikipedia-full --pack-name "Full Wikipedia" \
  --skip-urls-in <essentials pack folder> \
  --zim tools/library-build/out/downloads/wikipedia_en_top1m_nopic_2026-04.zim
$B build --out <library> <essentials pack> <medlineplus pack> tools/library-build/out/packs/wikipedia-full
```

| Step | Result | Time (M3 Max, shared with other jobs, `nice -n 15`) |
|---|---|---:|
| Download (32 ranged parts from 5 Kiwix mirrors) | 17.1 GB, SHA-256 matches | 20 min |
| `fetch wikipedia` (6 ZIM reader processes) | **971,778 articles**, 11.7 GB of markdown; 777,752 redirect stubs and pages under 400 letters skipped; 24,918 articles skipped as already in Essentials (WikiMed) | 25.5 min, 330 MB RAM |
| `build` (Essentials + MedlinePlus + Full) | 1,038,897 articles, **11,643,405 passages** (Full: 11,164,054 passages, 11.24 GB of passage text) | 26 min, 1.0 GB peak RAM |

| Built file | Size |
|---|---:|
| `index/library.sqlite` (all three packs) | **22.87 GB** (Essentials + MedlinePlus alone: 0.90 GB) |
| `LICENSES-wikipedia-full.md` | 255 MB |
| `LICENSES.md` | 18.0 MB (unchanged; Full is not listed in it) |
| `packs/wikipedia-full-2026-11-14/` in the dev library (markdown copies, input for stick rebuilds) | 13 GB; on a stick only `pack.toml` (`make-stick.sh` leaves the markdown out) |

The Full pack adds about 22 GB of index to a stick (index text plus FTS5 data for 11.2 million passages).

Per-pack files (2026-11-15, `library-build split` of the index above; `docs/decisions/2026-11-15-library-index-connections.md`):

| File | Size |
|---|---:|
| `index/essentials.sqlite` | 893.1 MB |
| `index/essentials.vectors.bin` | 186.0 MB |
| `index/medlineplus.sqlite` | 8.8 MB |
| `index/medlineplus.vectors.bin` | 1.9 MB |
| `index/wikipedia-full.sqlite` | 21.97 GB |
| `index/wikipedia-full.vectors.bin` | 380.9 MB |

### Vectors (lead passages only)

`library-build embed ... --reuse <old vectors.bin> --reuse-index <old library.sqlite> --lead-only-pack wikipedia-full` embeds one passage per Full article, its lead (the first of the first 3 passages that is mostly prose, since passage 0 is often the infobox); the other 10,192,276 Full passages are keyword search only (`docs/decisions/2026-11-14-wikipedia-full-lead-vectors.md`). Every passage of the pack would have been 4.38 GB of vectors and about 15 to 23 hours of embedding.

| | Vectors | Size | Time |
|---|---:|---:|---:|
| Essentials + MedlinePlus, reused | 479,351 | | seconds |
| Full leads, embedded (bge-small-en-v1.5 Q8_0, Metal) | 971,778 | | 5,464 s (178 a second, machine shared) |
| `index/vectors.bin` | 1,451,129 | **568.8 MB** | |

### Search speed with both packs (2026-11-14)

Retrieval benchmark (`eval retrieval`, the 60 questions of `evals/retrieval/labels.json`, `search_hits` with 5 results, each run a fresh process so word counts are not cached), on the M3 Max with the index on its SSD, warm OS cache, while other agents kept the machine at a load average near 100. Not measured on the 8 GB baseline laptop or a real stick (`docs/manual-tests.md`, "Baseline laptop").

| Index | Search | p50 | p90 | Tuning hit@5 | Paraphrase hit@5 |
|---|---|---:|---:|---:|---:|
| Essentials + MedlinePlus (0.9 GB) | keyword | 106 ms | 189 ms | 0.743 | 0.375 |
| Essentials + MedlinePlus (0.9 GB) | hybrid | 119 ms | 205 ms | 0.943 | 0.542 |
| + Full Wikipedia (22.9 GB) | keyword, every word searched | 6,139 ms | 13,690 ms | 0.714 | 0.333 |
| + Full Wikipedia | keyword, common words left out | 141 ms | 256 ms | 0.743 | 0.250 |
| + Full Wikipedia | hybrid, lead vectors | 163 ms | 269 ms | 0.857 | 0.500 |

The "every word searched" row was measured at a higher load (about 150), so its gap is overstated by perhaps 2 times; it was seconds either way. Common words are left out of the candidate search only on indexes over 2 million passages (`docs/decisions/2026-11-14-library-search-large-index.md`); Essentials alone is searched exactly as before (same results, checked on all 60 questions).

Through the app (`prepstick` on a stick folder with the three packs, hybrid on, no chat model): `/api/library/search` 51 to 466 ms for eight first-time questions (the slowest counts its common words once, then they are cached), browse lists 2 to 17 ms (971,778 articles in one category, offset 50,000 in letter S: 5 ms, title prefix "Hypo": 2 ms), an article of 90 passages 2 ms, start to listening 0.3 s (vectors attach in 18 ms). The first answer source check of a session counts its words once: 48 words took 1.6 s, then 0 ms.

Known effect: a common word that matters mostly in titles counts only through ranking. "battle of gettysburg" puts the article "Battle of Gettysburg" 6th (Gettysburg, Pennsylvania first), since "battle" is in 323,000 passages. Matching left-out words on titles only (`title : "battle"`) cost 300 ms per word and was not kept.

### Space on a 64 GB stick

A 64 GB stick holds about 64.0 billion bytes (59.6 GiB) on exFAT. Sizes in GB (10^9 bytes):

| Part | Size |
|---|---:|
| Chat models: Qwen3.5 4B Q4_K_M 2.74, Qwen3.5 9B Q4_K_M 5.68 | 8.42 |
| Vision projectors for 4B and 9B (Workstream A) | 1.59 |
| Speech model `ggml-base.en` (Workstream B) | 0.15 |
| Search model bge-small-en-v1.5 | 0.04 |
| App, engines for Windows, macOS, Linux, licenses (estimate) | about 1.0 |
| Maps: world overview 0.59, North America to zoom 13 with Greenland (basemap 9.00, place search 0.27), Buncombe County topo pack 0.04 | 9.90 |
| Library, Essentials only: index 0.90, vectors 0.19, pack files 0.19, `LICENSES.md` 0.02 (the 2026-12-19 growing food manuals add 0.0025) | 1.30 |
| **Full Wikipedia added**: index +21.97, vectors +0.38, `LICENSES-wikipedia-full.md` 0.26 | **22.61** |
| **Total with the Full pack** | **about 45.0** |
| Left for chats, notes, user documents, and later packs | about 19.0 |

Without the Full pack the stick uses about 22.4 GB. MedlinePlus (left off by default) would add 0.01 GB.

The map sizes are measured files (2026-12-02): `basemap-north-america.pmtiles` is 8,996,928,600 bytes and `gazetteer-north-america.sqlite` 273,145,856 bytes (`docs/maps.md`, "North America"; budget in `docs/decisions/2026-12-02-north-america-maps-size.md`). Every sold stick carries the North America pack (`docs/decisions/2026-12-02-north-america-map-on-every-stick.md`). This total is added up from file sizes, not read from a real stick.

Checked with `scripts/make-stick.sh --include-pack wikipedia-full` (2026-11-14, macOS only, `--allow-unvetted-models`): the script rebuilt the index for Essentials + Full (1,219 s), reused 1,446,320 vectors and embedded 69, and wrote `library/` at **23.9 GB** (index 22.86 GB, vectors 0.57 GB, `LICENSES-wikipedia-full.md` 0.26 GB, `LICENSES.md` 0.02 GB, Essentials originals and pictures 0.20 GB, no markdown copies). The whole run took 22 minutes.

## Self-reliance pack (`self-reliance`)

An optional pack of 62 books published before 1931 (public domain in the United States) on farming, gardening, food storage, carpentry, masonry, blacksmithing, knots, woodcraft, animal care, beekeeping, soap, and household skills. Left off a stick unless `make-stick.sh --with-pack self-reliance` asks for it. Rules (what is left out, the trademark, ranking, labels) and the benchmark: `docs/decisions/2026-11-16-self-reliance-book-pack.md`.

### Source and license records (public domain)

The source list is `tools/library-build/data/self-reliance-books.json`: per book the Project Gutenberg id, title, author, year of the edition transcribed, and topic, plus `left_out` with the books looked at and refused and why. The source URL is `https://www.gutenberg.org/ebooks/<id>`. Texts are read from the PGLAF mirror, `https://gutenberg.pglaf.org/cache/epub/<id>/pg<id>.txt`, one request every 2 seconds, cached in `tools/library-build/out/cache`. The Project Gutenberg header, license, and every paragraph naming Project Gutenberg are removed, so the shipped text carries no trademark (license paragraph 1.E.2). Credit line per article: `Historical book: <title>, by <author>, <year>. Public domain in the United States (published before 1931).` Category: the book's topic. Medical, poison, spraying, explosive, and firearm sections, subsections, and paragraphs are left out (`tools/library-build/src/gutenberg.rs`, `SECTION_HAZARDS` and `PARAGRAPH_HAZARDS`), plus each book's `drop_sections` (oven and cold-pack canning). Each book's `sha256` pins the text as reviewed; a text that differs is skipped (`fetch gutenberg --record-hashes` prints the hashes).

### Build (2026-11-16)

```sh
cargo build --release -p library-build
B=target/release/library-build
$B fetch gutenberg --out tools/library-build/out/packs/self-reliance \
  --pack self-reliance --pack-name "Self-Reliance Books"
# build into a scratch folder: `build` writes LICENSES.md for only the packs it is given
$B build --out tools/library-build/out/self-reliance-lib4 tools/library-build/out/packs/self-reliance
$B embed --index tools/library-build/out/self-reliance-lib4/index/self-reliance.sqlite \
  --engine <llama-server> --model-file <bge-small-en-v1.5-q8_0.gguf> --model-id bge-small-en-v1.5-q8_0 \
  --query-prefix "Represent this sentence for searching relevant passages: " \
  --reuse <earlier self-reliance.vectors.bin> --reuse-index <earlier self-reliance.sqlite>
# then copy index/self-reliance.* and packs/self-reliance-<date>/ into the library;
# the library's own LICENSES.md is left alone (make-stick.sh writes one per stick)
```

| Step | Result |
|---|---|
| `fetch gutenberg` | 62 books (23 MB of text), 1,207 articles; 40 sections and subsections and 223 paragraphs left out by the safety rules, 210 Project Gutenberg notices removed |
| `build` | 15,106 passages, `index/self-reliance.sqlite` 34.4 MB |
| `embed` (M3 Max; the first build embedded all 15,151 passages in 96 s) | `index/self-reliance.vectors.bin` 5.9 MB, 14,909 vectors reused, 197 embedded |
| `make-stick.sh --with-pack self-reliance` (2026-11-16, macOS only, scratch output) | `library/index/self-reliance.sqlite` and `.vectors.bin` copied, `LICENSES.md` lists all 1,207 book articles, `library/` 39 MB |

On a stick the pack adds about 40 MB (index and vectors; the markdown copies are left out).

## Follow-up

- Done 2026-11-14: `build_library` streams article bodies, and sticks no longer carry the `packs/` markdown copies (`docs/decisions/2026-11-14-library-large-pack-build.md`).
- Switch Army manual URLs to armypubs.army.mil if it becomes reachable.
- Fetch poisonhelp.hrsa.gov if it starts answering scripted requests.
- Measure cold search time on the real 64 GB stick.
