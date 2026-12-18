# Open source repository and a free download

- Date: 2026-12-18
- Status: accepted

## Decision

- The repository is public, and the app, launchers and tools are MIT licensed (`LICENSE`). Bundled library, maps and models keep their own licenses.
- Every download is free: the full Prep Stick file, the add-ons and Prep Stick Maker are all on the public download page (`docs/download-page.md`). There is no private bucket, no signed or expiring link, and no purchase step. This replaces the website gating in the "Copy policy" of `2026-11-16-digital-edition-install.md`; the rest of that record stands.
- Private planning notes left the tree before the repository went public: the owner's task list, competitor research, the v1 plan, a marketing brief and the key runbook. What a release needs from them is now in public docs: `docs/update-keys.md` (keys, without where any key is kept), `docs/manual-tests.md` (checks on real hardware), and the signing secret names in `docs/release.md`. The stick layout is in `docs/packaging.md` ("What is on a stick"). Pricing notes were taken out of `docs/plans/2026-11-16-launch-and-solomon-ideas.md`, and machine paths out of the eval result files.
- Git history is not rewritten. Older decision records and plans still name the removed files; those files are in the history.

## Why

The app is open source, so charging for the same files on a download page buys nothing and adds a store, a private bucket and link signing to run. A free download needs none of them. Rewriting history to drop the removed notes was weighed and not wanted: they hold no secrets (a full-history scan with gitleaks and trufflehog found none).

## Follow-up

- The download page on the marketing site says the download is free.
