# Read Without the App: the no-app fallback folder

Some computers will not run Prep Stick: a work laptop that blocks programs on USB sticks, an old computer, or a broken launcher. For those, the stick root holds a folder named `Read Without the App` with plain HTML pages that open in any browser from `file://`. `README.txt` tells the user to open it and double-click `index.html`.

Decision record: `docs/decisions/2026-11-16-no-app-fallback-folder.md`.

## What is in it

| Path | What |
|---|---|
| `index.html` | When to use the folder, the Quick Topics as a grid, the original PDFs, a link to the credits |
| `topics/<slug>.html` | One per Quick Topic: its articles |
| `articles/<id>.html` | One per article: text, pictures between paragraphs, "Open the original PDF" and a `PAGE n` link at each part for articles made from a PDF, then source, license and credit |
| `credits.html` | Source URL, license and credit of every article and PDF, and every picture with its article and source URL |
| `style.css` | Field Kit tokens; Night by default, Day when the computer asks for light, black on white when printed |
| `images/<pack>/<file>` | The pictures the articles use, copied from the pack folder |
| `pdf/<pack>/<file>.pdf` | The original PDFs of the packs |
| `licenses/Wikipedia-CC-BY-SA-4.0.txt` | The CC BY-SA 4.0 notice, when a page holds WikiMed text. Those pages also show the license URL and what changed |
| `.prepstick-fallback` | JSON: packs, topics, counts, files and bytes. Marks the folder as built by the tool, so a later run may replace it |

The pages have no scripts, no forms and no external links or pictures. Each page has a Content-Security-Policy (`default-src 'none'`, pictures and styles from the folder only), so even a stray reference cannot reach the network. Article markdown is turned into HTML with raw HTML shown as text, links reduced to their text, and markdown pictures reduced to their alt text. Source URLs are printed as text, not links.

## Which articles

The Quick Topics are the app's own list, `ui/src/lib/quickTopics.json` (the Library page reads the same file). For each topic, in the app's order:

1. The first of its `categories` that exists in the packs: all of that category's articles (up to `--max-per-topic`, 400).
2. If that gives fewer than `--per-topic` (10) articles, the best search hits for its `query` fill the rest: articles from the government guides and drug labels first (search weight above 1), then WikiMed. Drug labels (category Medicines) are left out of the search fill, since they match everyday words such as "dose", "skin" and "heat"; they appear under the Medicines topic.

Only the packs given with `--pack` are used (default: `essentials`, or every pack except Full Wikipedia when the library has no Essentials pack, as in the release CI's seed library). An article in several topics is written once; its breadcrumb points to the first topic.

## Building it

```text
cargo build --release -p library-build
target/release/library-build fallback --library <stick>/library --out "<stick>/Read Without the App"
```

`--library` is a built library with `index/<pack>.sqlite` and the pack folders (`packs/<pack>-<date>/images/`, `originals/`). Options: `--pack ID` (repeatable), `--per-topic N`, `--max-per-topic N`, `--search-skip-category NAME` (repeatable), `--topics FILE`, `--pdf FILE` (repeatable, keeps only those PDFs), `--budget-mb N` (300).

The folder is written beside the output under a temporary name. At the end the old folder is moved aside, the new one moved in, and the old one removed; a run that was stopped leaves `.<name>.tmp-<pid>` or `.<name>.old-<pid>` folders, which the next run removes. An existing output folder is replaced only when it holds `.prepstick-fallback`; any other non-empty folder is refused. Over the budget, nothing is written and the command fails.

`scripts/make-stick.sh` builds it from the image's own `library/` (so it holds only packs on the stick) when `target/release/library-build` exists. `--fallback DIR` copies a prebuilt folder instead, and `--no-fallback` leaves it out. `--require-all` (release builds) fails without it and refuses `--no-fallback`.

## Size

Budget: 300 MB. Built from `dev-stick` on 2026-11-16 (Essentials pack): 362 articles, 114 pictures (11.6 MB), 11 PDFs (53.3 MB: the Army survival and first aid manuals, FEMA "Are You Ready?", and the USDA Complete Guide to Home Canning), 504 files (with the CC BY-SA notice), **70.4 MB** in all. The PDFs are the largest part; they are also in `library/packs/`, so the folder adds about 70 MB to the stick.

## Updates

Update files carry the folder as the required component `fallback` (`docs/update-file-format.md`, `components`). A full update file holds the whole folder and replaces it. `make-update` (U3) takes the folder from the stick image that `make-stick.sh` built, so it always matches the release's library.

## Checked

- All pages open from `file://` in Chrome with no network requests other than `file://` (style sheet and pictures), no console errors and no scripts.
- Every `href` and `src` in every page resolves to a file in the folder (3,509 links, none broken).
- `make-stick.sh` builds it into the image, and `SHA256SUMS` lists and checks its files (names with spaces work).
- Unit test: `library-build` builds it from `fixtures/library/seed` and checks for scripts, external links and broken links, the replace rule and the budget.
