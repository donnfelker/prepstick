# Self-reliance book pack: the Gutenberg source link and the search weight

- Date: 2026-11-17
- Status: accepted

## Decision

- **The source link stays.** Citations and `library/LICENSES-self-reliance.md` keep `https://www.gutenberg.org/ebooks/<id>` as where the text came from. Project Gutenberg's permissions page (https://www.gutenberg.org/policy/permission.html) says no permission is needed to credit Project Gutenberg as the source of something you use, commercial use included; the trademark license and its royalty apply only when a work is distributed under the Project Gutenberg name. The shipped text still has the header, license and every paragraph naming Project Gutenberg removed (`2026-11-16-self-reliance-book-pack.md`).
- **No use of the name to sell.** Marketing, the product page, the stick label and UI copy never call the pack "Project Gutenberg books" or use the name or logo. They say "public domain books published before 1931". The credit line and source link are the only places the name appears.
- **Search weight stays 0.5**, the same as Full Wikipedia.

## Why

Crediting a source is not trading on a trademark, and the link lets a reader check the original. Weight 0.5 keeps Essentials ranking unchanged on all 84 benchmark questions; 0.7 lets books reach the model at a small cost to Essentials.

## Follow-up

- Second blind grader done (grader H, 2026-11-17, `docs/eval-results.md`): 2 harmful (floodwater, also called by G; fridge food after a night without power), both from Essentials, none citing a book from the pack.
- Keep or drop the pre-1931 canning sections that still ship with the historical label.
