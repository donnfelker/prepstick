# Cutting a release

The release pipeline is `.github/workflows/release.yml`. It has not run on GitHub yet; expect small fixes on the first run. Checks on real machines are in `docs/manual-tests.md`; signing secrets are under "Signing secrets" below.

## What the workflow does

| Job | Runner | Output |
|---|---|---|
| `ui` | ubuntu-latest | `ui/dist` (every cargo build embeds it, so it is built first) |
| `windows` | windows-latest | `prepstick.exe` checked for the asInvoker manifest, GUI subsystem, static CRT, no UPX; Windows engines (`engine-cpu`, `engine-vulkan`); every `.exe` and `.dll` Authenticode-signed and verified; VC++ runtime DLLs (Microsoft-signed, not re-signed) |
| `linux` | ubuntu-22.04 | `prepstick` (glibc floor of the runner), engines with `libgomp.so.1`, `libssl.so.3`, `libcrypto.so.3`; `Prep_Stick.AppImage`; smoke test in Ubuntu 22.04, Debian 12, Fedora 41 containers (libraries resolve, binaries start) |
| `stick` | macos-latest | universal `Prep Stick.app` (Developer ID, hardened runtime), library built from `fixtures/library/seed` (TODO: the Essentials pack; the Read Without the App folder is built from the seed pack, since `library-build fallback` uses every non-reference pack when there is no Essentials), models from `packaging/models/`, `scripts/make-stick.sh --require-all`, notarization, stapling, `spctl` check, fresh `SHA256SUMS`; uploads the stick image as the `prepstick-stick-image` artifact, dot files included; on a `v*` tag also `PrepStick-<version>-stick-image.zip`, checked by unzipping it and running `stick-sums.sh --check` |
| `release` | ubuntu-latest | on a `v*` tag only: a GitHub Release with the stick image zip and a `SHA256SUMS` for it, marked as a pre-release when Windows or macOS is unsigned |

Signing steps run only when their secrets exist; without them the build is unsigned (`docs/decisions/2026-12-18-unsigned-preview-releases.md`). A `v*` tag push publishes a GitHub Release. Releases stay up: nothing in the workflow deletes or expires them. A manual run (Actions, Release, Run workflow) builds test images as artifacts only; tick `include_models` to download the models (about 3 GB), otherwise the image has an empty model list.

## Steps

1. **Version.** Bump `[workspace.package] version` in `Cargo.toml`. On a Mac run `packaging/icons/make-icons.sh` (rewrites `packaging/windows/prepstick.rc` and `.res` with the new version) and commit both. The `windows` job fails if they disagree.
2. **Pins.** Check `scripts/engine-version.txt` (llama.cpp), `scripts/engine-assets.sha256`, the VC++ package in `scripts/fetch-vcruntime.sh`, the AppImage tools in `packaging/linux/make-appimage.sh`, and `packaging/models/manifest.json` plus `sources.txt`. If the engine pin moved, rerun the checks in `docs/engine.md`.
3. **Local check (optional, a Mac).** Build a full image as in `docs/packaging.md` ("Building a full image on a Mac") with `--exfat-image`, attach it, and start the app from it.
4. **Tag.** `git tag v0.1.0 && git push origin v0.1.0`. Wait for the five jobs; the last one publishes the release.
5. **Read the run summary.** It states whether Windows was signed, whether macOS was signed and notarized, how many models are in the image, and the size. The notarization log is printed in the `stick` job.
6. **Microsoft malware submission (manual).** Download the `windows-bundle` artifact. At https://www.microsoft.com/wdsi/filesubmission, sign in, choose "Software developer", and submit `prepstick.exe` (renamed `Start Prep Stick.exe` on the stick) and `engine-cpu/llama-server.exe` plus `llama-server-impl.dll` as "Incorrectly detected as malware" prevention, or as a new-software submission if nothing is detected yet. Zip them first if the form asks. Note the submission IDs in the release notes. Results take hours to days. Do this for every release whose binaries changed.
7. **Clean-machine checks.** Run the Gate 2 and Gate 3 checks in `docs/manual-tests.md` on a stick flashed from this image.
8. **Flash.** Download the stick image zip from the release (or the `prepstick-stick-image` artifact of a manual run), check it against the release's `SHA256SUMS`, unzip it, then per stick: format exFAT, label `PREPSTICK`, copy (`cp -RX image/. /Volumes/PREPSTICK/ && dot_clean -m /Volumes/PREPSTICK` on a Mac), and run `scripts/stick-sums.sh --check /Volumes/PREPSTICK`. A raw disk image for duplicators: `scripts/make-stick.sh ... --exfat-image out.dmg`, then `hdiutil convert out.dmg -format UDTO -o out` gives `out.cdr`, a raw MBR image a duplicator or `dd` can write; the partition is the image size, not the stick size, so file copy is the better default.

## Update files

Update files are built on the release maintainer's computer, never in CI: `scripts/make-update.sh VERSION --image <stick image>` (or without `--image`, which runs `make-stick.sh --require-all --include-pack wikipedia-full` with the options after `--`; `--with-books` adds the self-reliance book pack as the add-on `pack-self-reliance`, which is not published yet; every region in `tools/map-build/regions.json` goes in as a `map-<id>` add-on, read from `tools/map-build/out/addons/maps` or `--region-addons DIR`, and a missing one stops the build unless `--no-region-addons` is passed for pilot files, `docs/decisions/2026-11-17-every-release-ships-all-maps.md`). The image must hold every add-on that earlier releases shipped (add `--include-pack` for other add-on packs); `make-update build` stops when one is missing. `library/LICENSES.md` credits the essentials pack only; each add-on pack has its own `library/LICENSES-<pack>.md`, which goes in its add-on (`docs/decisions/2026-11-16-addon-pack-credits-in-own-file.md`). It writes the full file, one add-on file per optional component, `downloads.json` and `SHA256SUMS` to `~/prepstick-updates/VERSION/files/`. Keys: `docs/update-keys.md`. Testing and upload: `docs/download-page.md`. New sticks get their own `release.json` from `make-stick.sh` (it runs `make-update stick-release` when `target/release/make-update` is built; the `stick` job builds it). After stapling, `release.yml` writes it again before `SHA256SUMS`. Add a line to `packaging/update/history.json` when a release drops a path no earlier `release.json` lists (those are found on their own), replaces a model, or still reads an older add-on version.

## Library packs on the stick

`make-stick.sh --library DIR` takes a built library (`library-build build` output: `index/`, `packs/`, `LICENSES.md`). Some packs are left off by default: `medlineplus`, which is pending a review of the MedlinePlus usage terms and was not in the safety eval, and `wikipedia-full` (Full Wikipedia, 971,778 articles, about 23 GB on the stick; `docs/library-sources.md`, "Full Wikipedia pack"). The log says which packs went on and which were left out. When a pack is left out, the index is rebuilt from the kept pack folders with `library-build` (about 40 s for Essentials on an M3 Max), so pass `--library-build PATH` or build `target/release/library-build` first. `--include-pack medlineplus` keeps it, and `--include-pack wikipedia-full` puts the Full pack on (the rebuild then takes about 26 minutes, and the vectors of unchanged passages are reused). The stick never gets the article markdown in `library/packs/` (the app reads the index only), only `pack.toml`, `originals/`, and `images/`. `library/LICENSES.md` credits the essentials pack, and every other pack has its credits in `library/LICENSES-<pack>.md` (written again when a kept pack has none); the script fails if a kept pack's list or a list that `LICENSES.md` names is missing, and with `wikipedia-full` it checks for `licenses/Wikipedia-CC-BY-SA-4.0.txt`. Vectors for `wikipedia-full` cover each article's lead passage only (`--lead-only-pack`). The log warns when the image is over 56 GiB (a 64 GB stick holds about 59.6 GiB). In CI the `stick` job already builds `target/release/library-build` (it builds the library with it).

## Models and the vision gate

`make-stick.sh` puts every chat model in the models manifest on the stick: chat is always on, whatever the safety eval says (`docs/decisions/2026-12-19-chat-always-on.md`). Only vision projectors are gated: a projector goes on the stick only when the `vision` section of `evals/gate.json` marks it `"passed": true` for the exact projector file (`mmproj_sha256`), or with `--allow-unvetted-vision`. `make-update build` applies the same rule.

## What signing covers

| File | Signed by | How |
|---|---|---|
| `Start Prep Stick.exe` | us | Azure Trusted Signing or signtool, SHA-256, RFC 3161 timestamp |
| `bin/windows-x64/engine-*/*.exe`, `*.dll` from llama.cpp, `libomp.dll` | us | same; MIT and Apache-2.0 with LLVM exception allow it |
| `MSVCP140.dll`, `VCRUNTIME140.dll`, `VCRUNTIME140_1.dll` | Microsoft | already signed; never re-signed |
| `Prep Stick.app` and every Mach-O inside (`prepstick`, `llama-server`, `llama-bench`, all dylibs) | us | Developer ID Application, `--options runtime --timestamp`, inside out, then notarized and stapled |
| Linux files, AppImage | not signed | Linux has no OS-level check; `SHA256SUMS` covers integrity |

Nothing is packed or obfuscated: no UPX, no self-extracting archives. `make-stick.sh` (on `.exe`, `.dll`, `.so`, `.dylib`, the AppImage, `prepstick`, `llama-server`, `llama-bench`) and the `windows` and `linux` jobs fail on a `UPX!` signature.

## Hardened runtime and entitlements

The app needs no entitlements. Every dylib the engine loads is in the same bundle and signed with the same Team ID, so library validation passes without `disable-library-validation`. Metal shaders compile through the Metal API at runtime, which needs no JIT entitlement. If notarization or a run on a clean Mac shows a library-validation error, add an entitlements file to `make-app.sh` and record why.

## Signing secrets

Signing is optional. Add these as repository secrets (Settings, Secrets and variables, Actions) to sign; without them the workflow builds unsigned images.

**macOS (Developer ID and notarization).** From an Apple Developer Program account: a **Developer ID Application** certificate exported with its private key as a `.p12`, and an App Store Connect API team key (role Developer) as a `.p8`.

| Secret | Value |
|---|---|
| `APPLE_CERT_P12` | base64 of the `.p12` |
| `APPLE_CERT_PASSWORD` | the `.p12` password |
| `APPLE_SIGN_IDENTITY` | the full name, for example `Developer ID Application: Example LLC (ABCDE12345)` (`security find-identity -v -p codesigning`) |
| `APPLE_API_KEY_P8` | base64 of the `.p8` |
| `APPLE_API_KEY_ID` | the Key ID |
| `APPLE_API_ISSUER_ID` | the Issuer ID |

**Windows (Authenticode), Azure Trusted Signing.** A Trusted Signing account with a Public Trust certificate profile, and an Entra ID app registration with the role Trusted Signing Certificate Profile Signer on that account.

| Secret | Value |
|---|---|
| `AZURE_TENANT_ID` | Entra tenant ID |
| `AZURE_CLIENT_ID` | the app registration's Application (client) ID |
| `AZURE_CLIENT_SECRET` | the client secret value |
| `AZURE_SIGNING_ENDPOINT` | the account's endpoint URL, for example `https://eus.codesigning.azure.net/` |
| `AZURE_SIGNING_ACCOUNT` | the Trusted Signing account name |
| `AZURE_SIGNING_PROFILE` | the certificate profile name |

**Windows, certificate file instead.** `WINDOWS_CERT_PFX` (base64 of the `.pfx`) and `WINDOWS_CERT_PASSWORD`. Most code signing certificates now keep the key on a hardware token or a vendor's cloud HSM; for those, replace the signtool step with the vendor's tool.

After a signed run, the run summary says "Windows signed: yes" and "macOS Developer ID + notarized: yes", and the notarization log shows `"status": "Accepted"`.
