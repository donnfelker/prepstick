# No-app fallback folder (I4)

- Date: 2026-11-16
- Status: accepted

## Decision

Every stick has a `Read Without the App/` folder at its root, built by `library-build fallback` and copied in by `make-stick.sh` (details in `docs/fallback-folder.md`):

- Plain HTML with no scripts and a `default-src 'none'` Content-Security-Policy. Opens from `file://` in any browser. No links out: source URLs are text.
- Contents: the app's Quick Topics and their articles with pictures, a credits page, and every original PDF of the Essentials pack (11 files, 53 MB) under `pdf/<pack>/`. Built from the Essentials pack only by default (a library with no Essentials pack, such as the release CI's seed fixture, uses every pack except Full Wikipedia), from the stick's own `library/`, so a pack left off the stick (MedlinePlus, Full Wikipedia) never shows up in it.
- Article choice per topic: the category the app opens (all of its articles), filled to at least 10 with search hits, government guides and drug labels before WikiMed, and drug labels left out of the search fill.
- Budget 300 MB, enforced by the tool. Measured: 70.4 MB.
- The Quick Topics list moves from `ui/src/lib/quickTopics.ts` to `ui/src/lib/quickTopics.json`, read by both the UI and the tool, so the two never drift. This amends the list location set in `2026-11-05-library-browse-ui.md`.
- Markdown is rendered by `pulldown-cmark` (MIT, build tool only, default features off) with raw HTML shown as text.
- System font stacks named after the Field Kit fonts (Barlow Condensed, Barlow, JetBrains Mono) with common fallbacks. The woff2 files are not copied.
- Field Kit page titles are 52px on wide screens and 34px on phones, below the 52 to 88px range: article titles run long ("ATP 3-50.21, Chapter 3: Water"), and the folder has no app shell. The header has the shield mark as inline SVG.
- WikiMed (CC BY-SA 4.0) pages show the license URL and what changed, and the folder carries its own copy of `licenses/Wikipedia-CC-BY-SA-4.0.txt`. `credits.html` lists every picture with its article and source URL.
- `make-stick.sh --require-all` refuses `--no-fallback`.
- Update files carry the folder as the required component `fallback`.
- The PDFs are copied into the folder rather than linked into `library/packs/<pack>-<date>/originals/`.

## Why

- The folder exists for a computer that will not run the app, so it can rely on nothing but a browser. Scripts would be blocked on some locked-down computers anyway, and the CSP makes "no network" checkable.
- Same topics as the app: someone who used the app finds the same buttons. A category with one or two articles (Food, Power outages) would make a thin page, so search hits fill it. Plain search order put drug labels (Verapamil under CPR, Clonazepam under CPR) and weak WikiMed pages near the top; preferring the weighted sources and skipping drug labels gave lists made of the Army manuals, CDC, Ready.gov and EPA pages.
- Copying the PDFs costs 53 MB but keeps the folder whole: a pack folder's name has its date, which changes with a library update, and the folder is one update component on its own.
- Hand-written markdown conversion would miss tables and nested lists; `pulldown-cmark` is small, has no TLS or network code, and never ships on the stick.
- Bundling the fonts would add about 1 MB and tie the tool to `ui/node_modules`. The fallback stacks look close enough for reading pages.

Alternatives that lost: one big HTML file (slow to open on old computers, no pictures without data URLs), a PDF made from the articles (needs a PDF writer, cannot be searched with Ctrl+F as well in some readers, harder to update), and putting every Essentials article in the folder (65,800 articles, mostly WikiMed; far over the budget once pictures are in and of little use without search).

## Follow-up

- `make-update` (U3) must pack the folder as the required component `fallback`.
- The pending picture review (some CDC or Ready.gov pictures may be licensed stock photos, `docs/needs-donn.md`) covers `Read Without the App/images/` too: a picture taken out of the library must also leave this folder (rebuild it).
- If the Quick Topics change, rebuild the folder (it is built at every `make-stick.sh` run).
