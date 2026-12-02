# Update file components, add-on names and versions

- Date: 2026-11-16
- Status: accepted; its line on `library/LICENSES.md` naming every add-on pack is superseded by `2026-11-16-addon-pack-credits-in-own-file.md`

## Decision

`tools/make-update` sorts a stick image (`make-stick.sh --out`) into components by path, and builds one full file and one add-on file per optional component.

| Component | Required | Files |
|---|---|---|
| `app` | yes | everything not listed below: launchers, engines, licenses, `README.txt`, `models/manifest.json`, the embedding and speech models, `maps/ATTRIBUTION.md` |
| `model-standard` | yes | chat models below the Large tier, with their vision projectors |
| `library-essentials` | yes | the `essentials` pack and the library-wide files (`library/LICENSES.md`, `library/hazards.json`) |
| `fallback` | yes | `Read Without the App/` (I4) |
| `map-<region>` for the overview region | yes | the world map (I2), from `maps/region-<id>.json` with `"overview": true` |
| `large-model` | no | Large tier chat models, with their projectors |
| `wikipedia-full` | no | the `wikipedia-full` pack |
| `pack-<id>` | no | any other pack: `library/index/<id>.sqlite` and `.vectors.bin`, `library/packs/<folder>/`, `library/LICENSES-<id>.md` |
| `map-<region>` | no | `maps/<kind>-<region>.<ext>` for each other `maps/region-<region>.json` |

- **Add-on id = component id.** The file is `PrepStick-addon-<id>-<version>.prepstick-update`, the download name in `release.json` is the same without the extension, and the component in the stick's `release.json` has the same id. No mapping table.
- **Add-on versions come from the content**, so an unchanged add-on keeps its name across releases and stays compatible without anyone editing a list: a pack's `date` from `pack.toml`, a region's `built` from `region-<id>.json`, the Large model's manifest id (`qwen3.5-9b-q4_k_m`). The full release lists, per add-on, the version in the image plus any listed in `packaging/update/history.json`.
- **`--required <id>`** moves an optional component into the full file (a pack cleared for every stick, for example).
- **`min_stick_bytes`** of the full file is the required files rounded up to 128 KiB clusters, plus 1%, 512 MiB and 1 MiB (the launcher's margin and `.update/`). An add-on's is the full file's plus its own files. `--min-stick-bytes` overrides it.
- **Add-on files carry no launchers.** The running launcher applies them (`2026-11-16-add-ons-at-start.md`); `entries_first` is `release.json`.
- **`remove`** is `history.json`'s list plus every file of an earlier release's required components (from `--previous <release.json>`) that this image no longer has, unless that component became an add-on.
- **The stick's own `release.json`.** `make-stick.sh` runs `make-update stick-release`, which writes the full release plus the optional components in the image, the same shape the launcher writes after an update. Without it a sold stick's first update could not tell which add-ons it holds. `release.yml` builds `make-update` and writes the file again after stapling.
- **A model from an add-on that is not installed is not offered.** The launcher drops a chat model whose file is missing when no component of the stick's `release.json` lists it (`Manifest::drop_models_not_installed`). A missing file that is listed stays, so a damaged stick still gets the repair message.
- **Refused:** the older single index (`library/index/library.sqlite`), a file in `library/index/` that belongs to no pack, symbolic links, paths exFAT or Windows refuse, a full file without launchers for all four platforms (unless `--allow-missing-launchers`, for test images), a chat model or projector that has not passed `evals/gate.json` (unless `--allow-unvetted-models` or `--allow-unvetted-vision`), and an image whose files no longer match its `SHA256SUMS`.

## Why

- Sorting by path needs nothing new on the stick: `make-stick.sh` already lays packs, regions and models out by id. A per-file component tag would have to be kept up by every tool that writes the image.
- Content versions avoid the common mistake of a release forgetting to list the add-on versions it still reads, which would tell every owner that a working add-on is out of date.
- One id for component, add-on file and download name keeps the Update screen, the download page and `release.json` in step.

## Known limits

- `library/LICENSES.md` and `library/hazards.json` are written by `make-stick.sh` for the packs in the image, and travel in `library-essentials`. Build the image with every pack that ships as an add-on, so `LICENSES.md` names them all. A stick without some of those add-ons then lists credits for packs it doesn't hold, and its danger list may hold entries whose source passage is not on it. Each entry carries its own rule and quote, so the answer self-check still uses them.
- The full file of a release built from an image with only some regions lists only those regions (and `history.json` entries) as compatible add-ons.
