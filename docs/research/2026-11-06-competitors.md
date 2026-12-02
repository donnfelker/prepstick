# Competitor research: offline AI drives and survival tools

- Date: 2026-11-06
- Method: three research agents (Docket, Dracher, market scan) using web search, direct fetches, Shopify JSON, the Judge.me review feed, and public docs. Every fact below came with a source URL; "not stated" means the seller does not say. Etsy and Shopify blocked some fetches; the Internet Archive was down, so there are no archived copies.

## Summary

- Competitors win on **breadth**: many models, vision (photo ID), voice input, phone access over Wi-Fi, encryption, rugged or EMP-themed hardware, 128 GB and larger tiers.
- Prep Stick wins on **trust**: a vetted public-domain library with real citations, hybrid search, a safety eval, a general-answer warning, licenses on the stick, no uncensored models, no LAN exposure, and a working 8 GB baseline.
- The two named competitors market dangerous things: "uncensored" or "abliterated" models, "exact medical dosages", "Is it safe?" checks on mushrooms and pills, with one line of disclaimer or none. Both have credibility problems (Docket fails on 8 GB laptops; Dracher has reviews dated before its listing existed).
- **Solomon Survival Tech** (added 2026-11-16): a 256 GB drive ($129) or a $39 download with no AI on purpose, 6,500+ public-domain books, Wikipedia in summary form through Kiwix, and Protomaps maps (North America on the drive, 15 world regions in the download). Details, worldwide map sizes, and a digital edition design: `docs/research/2026-11-16-solomon-survival-tech.md`.
- **Name clash to check:** a June 2026 comparison table lists a product called "PrepStick" at prepstick.us, with AI and maps (https://deadnet.dev/blog/offline-survival-tools-compared). The site failed an SSL handshake, so it is unconfirmed.

## Head to head

| | Prep Stick | Docket Survival | Dracher AI Drive |
|---|---|---|---|
| Price | not set | $69 (Mini $79, Pro $199.99) | $119 / $129 / $199 bundles |
| Storage | 64 GB | 64 GB | 128 GB |
| Seller | | Sunday Labs LLC, San Francisco | PetSupernova LLC, Harrisonville MO |
| Models | Qwen3.5 4B, 9B (Apache 2.0) | 10 (0.6B to 14B): SmolLM2, Llama 3.2, Qwen 2.5, Gemma 2/3N, Qwen 2.5 VL, 2 uncensored Qwen 2.5 | 13 under aliases only; real models, sizes and licenses not stated; "abliterated" vision model |
| Vision | no (Qwen3.5 4B supports it with a 672 MB projector file) | yes (Gemma 3N 4B, Qwen 2.5 VL 7B) | yes (Eye, Eye Pro) |
| Voice input | no | not stated | yes (Whisper per a review) |
| Runtime | llama.cpp, bundled per OS and backend | llama.cpp llama-server | "local inference engine", not stated |
| OS | Windows, macOS, Linux | Windows, macOS (docs add Linux) | Windows, macOS, Linux |
| Install | none | none | contradictory ("no installation" vs "installs like any app") |
| RAM needed | 8 GB baseline tested | says 8 GB; two independent users needed 32 GB | 8 GB stated; verified complaint about long waits |
| Library | ~67k articles (CDC, FEMA, USDA, Army manuals, WikiMed, MedlinePlus off by default), FTS5 + vectors, browse index | "30+ survival guides", about 12 MB in their mockup, no source list | "18,003 manuals" (counts vary 17,800 to 18,003), size not stated |
| Citations | yes, from passages the model was shown | marketed; method undocumented; a reviewer could not upload PDFs | yes, but their own screenshot shows irrelevant matches |
| Own documents | yes | marketed, contradicted by a review | yes (PDF) |
| Maps | topo region (roads, hillshade, contours, flood zones, POIs), place search, pins | none on the stick (iOS app only) | world vector map, US street level, town search, ruler, "Ask AI" on a spot; no topo |
| Phone access | no | no | yes, over Wi-Fi (server listens on the LAN) |
| Encryption | no | AES-256 vault | AES-256-GCM notes |
| Online features | none | OpenRouter cloud, Hugging Face downloads, update checks | updates by ZIP; unconfirmed report of a call home each launch |
| Disclaimer | answers can be wrong, not professional advice | none found | one line in the listing |
| Safety testing | blind-graded eval, safety gate | none found | none found |
| Reviews | | 4.9 from 9 Etsy reviews, 145 sales | 4.2 from 63 on shop.com; brand store 4.89 from 56, but only 4 verified and 36 dated before the listing existed |

Sources: Docket listing https://www.etsy.com/listing/4471966641/docket-survival-offline-ai-drive-10, docs https://docs.docketoffline.ai/docs/survival/intro and /models/preinstalled, review https://crystalcascade14.medium.com/i-tested-an-offline-ai-with-no-digital-footprint-using-code-stories-and-a-molotov-cocktail-a23e52cb1849. Dracher product page https://www.drachershop.com/products/dracher-ai-offline-survival-drive (and `.json`), terms https://www.drachershop.com/policies/terms-of-service, firmware https://www.drachershop.com/pages/firmware-updates, reviews https://judge.me (widget feed for product 9256999256279), listing https://shop.com/products/9256999256279.

## The wider market

| Product | Price | What it is | AI | Notable |
|---|---|---|---|---|
| PortableMind (portablemind.io) | $69 software, $99 to $199 on a drive | USB | Qwen 3.5, text, vision, audio | 7 vision modes, confidence rating on every ID, voice, phone hotspot, PRO has US turn-by-turn GPS; no Linux |
| Off-Grid AI, Mountain Ready (offgridai.io) | from $129.95, 128 GB to 1 TB | USB | not stated | cited "Intel" tab that declines when the library lacks an answer, separate "unverified" chat tab, $79.95 add-on packs, US street and topo maps, photo "Scout" that refuses to confirm edibility |
| DEADNET (deadnet.dev) | free beta | 32 GB USB | Llama 3.1 8B, 3.2 3B | closest to Prep Stick: Army, FEMA, VA library, citations link to PDF page, browsable PDFs |
| OffGrid AI ToolKit | $149 / $249 with maps | USB | not stated | photo ID, 2,000+ prompts, 16 GB RAM |
| VaultAI (vaultai.us) | $399 to $599 | SSD | "42 models", image generation | |
| Solomon Survival Tech (go.solomonsurvivaltech.com) | $129 drive, $39 download | 256 GB USB or download | none, by design | 6,500+ books, Kiwix wikis, Protomaps maps (15 world regions in the download), encrypted file folder, bootable Linux; see `2026-11-16-solomon-survival-tech.md` |
| EVA by Macci | $149 | Windows only | not stated | |
| Prepper Disk | $165 to $297 | Raspberry Pi hotspot | none yet | Wikipedia, maps, WikiHow, iFixit, 60k ebooks, 20 devices |
| Kiwix Hotspot | CHF 260 to 330 | Pi hotspot | none | Wikipedia, Medical, Preppers bundles |
| Internet-in-a-Box | free / $58 unit | Pi | none | Kiwix, OSM, satellite images |
| Project N.O.M.A.D. | free (42k GitHub stars), PC from $150 | DIY PC | Ollama, Qwen 2.5 3B | Kiwix, Khan Academy, US maps (~10 GB), document search |
| SurvivorNet | $199.99 | 3D-printed Wi-Fi hub | none | 230 GB+ |
| HAVEN app | free / $29.99 | iOS, Android | 19 GGUF models + vision | plant ID, topo maps, Bluetooth mesh |
| Power Prepper app | trial, then unlock | Android | on-device | 3,700 books, plant and mushroom ID |
| Gridsend app | $19.99 | iOS | Gemma 4 E2B/E4B | camera, voice in and out, 75 vetted protocol cards |
| Others | $0 to $13 | phone apps | Gemma 3, Whisper, SDXL | Gridless, SurvivorAI (open source, cited), ECHO, DOOMSDAi |

Cheap "uncensored AI on a flash drive" listings ($30) ship abliterated models; see https://hackernoon.com/dont-buy-an-uncensored-ai-on-a-flash-drive-what-you-can-do-instead.

Price tiers: apps $10 to $50; budget USB $30 to $69 (64 GB); mainstream USB $99 to $149 (64 to 128 GB); USB with maps or GPS $199 to $249; SSD $399 to $599; Pi hotspots $200 to $330.

## What they have that Prep Stick lacks

Ranked by value to a real user against risk.

1. **Vision, used safely.** Reading labels, medicine packaging, and documents (OCR) is low risk and useful. Species ID is high risk (see below). Prep Stick's Qwen3.5 4B is natively vision-language: add `mmproj-F16.gguf` (672 MB, https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/tree/main) and start llama-server with `--mmproj`.
2. **Phone access over local Wi-Fi.** Many people in an outage have a phone and a laptop with a dying battery. Needs a deliberate design: LAN binding breaks our loopback-only rule, so it would need an opt-in switch, a pairing code, and a decision record.
3. **Voice input** (Whisper or Gemma 4 audio in llama.cpp). Helps when hands are busy or the user cannot type well.
4. **Original documents with their pictures.** Dracher and DEADNET show the source PDF page. Diagrams matter for first aid and knots; our reader shows text only.
5. **Map extras.** Town search exists; add a distance ruler and "ask about this spot". Turn-by-turn GPS (PortableMind PRO) is a large project.
6. **Vetted protocol cards** (Gridsend has 75). Same idea as our planned quick cards; this confirms the direction.
7. **Two clear modes** (Off-Grid AI): a cited library mode that declines when the library has no answer, and a separate general chat labeled unverified. Close to our general-answer warning, but clearer as two tabs.
8. **Encryption** of chats and notes. Useful if the stick is lost.
9. **Bigger tiers and add-on packs** (128 GB, 1 TB; $79.95 content packs). A business choice.
10. **Physical extras** (rugged or waterproof case, USB-C adapter, Faraday bag). Docket buyers praise the case most.

We should not copy: uncensored or abliterated models, "exact medical dosages", "Is it safe?" checks on mushrooms, plants or pills, cloud mode on an offline product, a dozen models with alias names, EMP claims.

## Vision: evidence on accuracy

- Small edge models (Qwen3-VL 2B to 8B, Gemma 3 4B, Q4) scored 24 to 45% on species ID with clean photos, 10 to 27 points lower on field photos, and named species that do not exist in 6 to 10% of answers (https://huggingface.co/papers/2609.11916.md).
- Mushroom benchmark of larger models: best 65% first-guess; even the best family called about 12% of poisonous mushrooms edible (https://quesma.com/blog/mushroom-llm-vision/).
- Dedicated apps identified poisonous mushrooms correctly 30 to 44% of the time (Clinical Toxicology 2023, https://pubmed.ncbi.nlm.nih.gov/36794335/).
- September 2026: a man in Japan was hospitalized after an AI app called poisonous tsukiyotake safe (https://letsdatascience.com/news/japanese-authorities-warn-against-ai-mushroom-identification-ff592f6f).

If Prep Stick adds vision: start with reading text and labels; for living things, describe the photo, search the library with that description, show the matches, state uncertainty, and never confirm that anything is edible or safe to touch or take.

## Recommendations for Prep Stick

1. Check the "PrepStick" name clash (prepstick.us) before any branding spend.
2. Add vision for reading labels and documents first (one 672 MB file on the existing model), with an eval like the safety eval.
3. Design phone access over Wi-Fi as an opt-in mode with pairing; decision record first.
4. Ship quick cards (already planned); show source page images in the reader.
5. Market the difference plainly: tested, cited, no uncensored models, works on 8 GB.
