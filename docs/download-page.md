# Download page and file hosting

What `https://updates.prepstick.ai` lists, and how the files are named and stored on Cloudflare R2. Every file on the page is a free download, Prep Stick Maker included, with no account and no purchase. The page itself is built by the marketing site; this is its spec. Nothing on the page is secret, and the app never fetches it: owners download files by hand (`docs/plans/2026-11-15-stick-updater.md`, "How the user updates").

## What a release produces

`scripts/make-update.sh VERSION` writes `~/prepstick-updates/VERSION/files/`:

| File | What it is |
|---|---|
| `PrepStick-<version>.prepstick-update` | The full update file: every required component (the app for all three OSes, the Standard model, the Essentials library, the world map, the no-app folder). Brings any earlier stick to this version, and repairs a stick of the same version. |
| `PrepStick-addon-<id>-<addon version>.prepstick-update` | One per optional component in the image that no earlier release published under the same name (`docs/decisions/2026-11-16-update-file-components.md`, `docs/decisions/2026-11-16-addon-files-built-once.md`). |
| `downloads.json` | The listing the page is made from (below), with the published add-ons this release reads. |
| `SHA256SUMS` | `sha256sum` lines for the files above, for owners who want to check a download. |
| `release.json` | The full release's file list with hashes. For the release records; not published. |

Add-on ids and versions:

| Add-on | File name | Version comes from | Rough size |
|---|---|---|---|
| Large model | `PrepStick-addon-large-model-qwen3.5-9b-q4_k_m.prepstick-update` | the model's manifest id | 6.6 GB |
| Full Wikipedia | `PrepStick-addon-wikipedia-full-2026-11-14.prepstick-update` | the pack's date | 23 GB |
| A library pack | `PrepStick-addon-pack-self-reliance-2026-11-16.prepstick-update` | the pack's date | varies |
| A map region | `PrepStick-addon-map-<region>-<built>.prepstick-update` | the region's build date | tens of MB to a few GB |

The full file is about 4 to 6 GB. Sizes on the page come from `downloads.json`, never from this table.

### `downloads.json`

```json
{
  "schema": 1,
  "files": [
    {
      "file": "PrepStick-1.7.0.prepstick-update",
      "kind": "full",
      "version": "1.7.0",
      "released": "2026-12-01",
      "bytes": 4812345678,
      "sha256": "…",
      "content_bytes": 4790000000,
      "min_stick_bytes": 5400000000
    },
    {
      "file": "PrepStick-addon-wikipedia-full-2026-11-14.prepstick-update",
      "kind": "addon",
      "version": "1.7.0",
      "component": "wikipedia-full",
      "component_version": "2026-11-14",
      "title": "Full Wikipedia",
      "released": "2026-12-01",
      "bytes": 22900000000,
      "sha256": "…",
      "content_bytes": 22880000000,
      "min_stick_bytes": 28500000000
    }
  ]
}
```

`bytes` is the download size, `content_bytes` what the files take on the stick before files that already match are skipped, `min_stick_bytes` the smallest stick it fits.

## What the page lists

1. **The newest release:** version and date, a **Download Prep Stick update** link to the full file, its size, and "Works on any Prep Stick, any earlier version." Under it, three steps: download the file, plug in the stick and leave the file in Downloads (or copy it onto the stick), start Prep Stick as usual. Leaving it in Downloads needs less room on the stick.
2. **Make a stick on your own drive:** Prep Stick Maker for Windows, macOS and Linux, beside the full file, with the steps in `docs/digital-edition.md`. Free, like every file here.
3. **Add-ons:** a table with the title, what it adds, size, and the download link. One line: "Apply the full update first, then add-ons. Start Prep Stick with the add-on file in Downloads."
4. **Older versions:** the full files of the last three releases, for Repair of a stick that is on one of them.
5. **Checking a download (optional):** the `SHA256SUMS` link, and the commands (`shasum -a 256 <file>` on a Mac, `certutil -hashfile <file> SHA256` on Windows, `sha256sum <file>` on Linux).
6. **Manual launcher replacement:** empty until a signing key leaks (`docs/update-keys.md`). Then: which sticks need it (by version), the download, and the steps.
7. **Bridge update:** only if a future launcher ever needs a new file format. The goal is never to need it.

Plain words, no medical, legal or survival claims (AGENTS.md rules), no em or en dashes mid-sentence.

## R2 layout

Public bucket `prepstick-updates`, served at `updates.prepstick.ai` (an R2 custom domain):

```
index.html, style.css                  the page
downloads.json                         copy of the newest release's listing
releases/<version>/PrepStick-<version>.prepstick-update
releases/<version>/downloads.json
releases/<version>/SHA256SUMS
releases/<version>/maker/               Prep Stick Maker for each OS (names in docs/digital-edition.md)
addons/<id>/<version built in>/PrepStick-addon-<id>-<addon version>.prepstick-update
```

- Add-ons live by id, not by release: an unchanged add-on keeps its name (its version comes from its content), so it is uploaded once and every release that reads it links the same file. Each build seals a file with a new random key, so building the same add-on twice gives other bytes and another SHA-256. `make-update build --published DIR` (which `make-update.sh` passes for every earlier release folder) therefore does not build an add-on whose file name an earlier `downloads.json` lists: it checks the published file (its SHA-256, and that the current keys verify and open it) and copies its entry into the new `downloads.json` and `SHA256SUMS`. Only add-ons the new `files/` folder holds need uploading. Keep every release folder under `~/prepstick-updates/`.
- `<version built in>` is the add-on's `version` in `downloads.json` (the release it was built with), so the page links `addons/<component>/<version>/<file>` for every add-on, published or new.
- An add-on built with keys that were rotated since fails that check. `make-update.sh VERSION --rebuild-addon <id>` builds it again; upload it to `addons/<id>/VERSION/`. The old file stays where it is for the launchers that hold the old keys.
- Keep every full file the page lists (the newest and three older). Older ones can move to a "past releases" listing or be deleted.
- Never replace a published file under the same name: a new build gets a new version.

### Response headers

Set on upload (`rclone` `--header-upload`, or the object's metadata):

| File | `Content-Type` | `Content-Disposition` | `Cache-Control` |
|---|---|---|---|
| `*.prepstick-update` | `application/octet-stream` | `attachment; filename="<name>"` | `public, max-age=31536000, immutable` |
| `SHA256SUMS` | `text/plain; charset=utf-8` | none | `public, max-age=31536000, immutable` |
| `index.html`, `downloads.json` | `text/html` or `application/json` | none | `no-cache` |

## Resumable downloads (range requests)

A 23 GB download will be interrupted. R2 answers `Range: bytes=<start>-` requests with `206 Partial Content` and sends `Accept-Ranges: bytes` and an `ETag` on the custom domain. Browsers use this for their Resume button, and `curl -C - -O <url>` continues a partial file.

- Do not put a Worker in front of the files unless it passes the `Range` and `If-Range` headers to R2 (the R2 binding's `get` takes a `range` option) and returns R2's `206`, `Content-Range` and `ETag`.
- Files above Cloudflare's cache size limit are served from R2 without the edge cache; ranges still work.
- After every upload, check one file:

```sh
curl -sI https://updates.prepstick.ai/releases/1.7.0/PrepStick-1.7.0.prepstick-update   # 200, Accept-Ranges: bytes, Content-Length
curl -s -r 0-7 https://updates.prepstick.ai/releases/1.7.0/PrepStick-1.7.0.prepstick-update   # prints PSUPDATE
```

and download it in full once and compare it with `SHA256SUMS`.

## Uploading

From the release maintainer's computer, after "Before publishing": `rclone copy ~/prepstick-updates/1.7.0/files r2:prepstick-updates/releases/1.7.0 --exclude 'PrepStick-addon-*' --exclude release.json`, each add-on file in that `files/` folder (the new ones; published ones are not there) to `addons/<id>/1.7.0/`, Prep Stick Maker for each OS to `releases/1.7.0/maker/`, then the newest `downloads.json` to the bucket root and the page. `rclone` uploads large files in parts. The R2 API token used for this has write access to this bucket only.

## Before publishing

1. Apply the full file to a fixture stick of every released version (1.0.0 onward) on Windows, macOS and Linux, then `scripts/stick-sums.sh --check` and start the app; chats and notes are still there.
2. Apply each new add-on to an updated stick and check it in the app (the model in the model list, the pack in search, the region on the map).
3. `make-update inspect <file>` on each file: version, kind, components, sizes.
