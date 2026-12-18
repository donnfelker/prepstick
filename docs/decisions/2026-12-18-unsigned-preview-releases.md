# Tag builds publish GitHub Releases, signed or not

- Date: 2026-12-18
- Status: accepted. Supersedes `2026-11-05-release-signing-gates.md`.

## Decision

- A `v*` tag push no longer fails without signing secrets. Signing still runs when the secrets exist, exactly as before (Azure Trusted Signing or a certificate file on Windows; Developer ID, notarization and stapling on macOS).
- The tag build publishes a GitHub Release (a `release` job with `contents: write`, the only job that can write): `PrepStick-<version>-stick-image.zip` and a `SHA256SUMS` for it. When Windows or macOS is unsigned, the release is marked as a pre-release and its notes say so. Releases are permanent; the workflow never deletes them.
- The stick image artifact keeps its dot files (`include-hidden-files: true`) and no longer expires after 14 days (the repository default applies). Before, `upload-artifact@v4` dropped `.metadata_never_index` and `.fseventsd/no_log`, so `stick-sums.sh --check` failed on a downloaded image (its `SHA256SUMS` lists `.metadata_never_index`). The zip step unzips its own zip and runs `stick-sums.sh --check` on it.
- The zip must stay under GitHub's 2 GiB limit for a release file; the step fails with a message when it does not. Bigger files (the full Prep Stick update file, about 5 GB) are hosted elsewhere (`docs/download-page.md`).

## Why

The app is open source, and code signing needs paid accounts that belong to whoever publishes the builds. Tagged builds that anyone can download, marked as unsigned previews, are more useful than no releases. GitHub artifacts expire and need a GitHub login to download; release files do neither.

## Follow-up

- GitHub Actions is still turned off for the repository, so no release has run yet. Turning it on, and pushing the first tag, are the owner's call.
- Builds from CI carry no update keys (`docs/update-keys.md`), so their launchers can't read update files.
