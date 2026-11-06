# Packaging and the stick image

How build outputs become a stick. Engine details are in `docs/engine.md`; numbers in `docs/spike-results.md`.

## Pieces

| Path | What it does |
|---|---|
| `scripts/engine-version.txt` | Pinned llama.cpp build (`b12110`). |
| `scripts/engine-assets.sha256` | SHA-256 of each release archive we use (from the GitHub release API, checked locally). |
| `scripts/fetch-engine.sh` | Downloads release archives and lays out `bin/<platform>/engine-<backend>/` with real files only (exFAT has no symlinks). Dev and CI tool. |
| `scripts/make-stick.sh` | Assembles the stick image folder from the launcher binaries, engine folders, models, library, maps, licenses, README, and launchers. Writes `SHA256SUMS`. |
| `packaging/macos/make-app.sh` | Builds `Prep Stick.app`: launcher in `Contents/MacOS/prepstick`, engine in `Contents/MacOS/engine-metal/`, engine LICENSE in `Contents/Resources/engine/`. Merges arm64 and x86_64 with `lipo` when both are given. Signs ad hoc, or with a Developer ID plus hardened runtime. |
| `packaging/macos/Info.plist` | Bundle metadata. `LSUIElement` is true (no Dock icon; the UI is in the browser and has Quit). Minimum macOS 13.3 (what the llama.cpp build targets). |
| `packaging/linux/start-linux.sh` | Copies `bin/linux-x64/prepstick` and `engine-*` to `~/.cache/prepstick/<version>/` once, then runs `prepstick --stick-root <stick>`. |
| `packaging/README.txt` | Stick-root instructions per OS. |
| `packaging/licenses/` | License texts copied to `licenses/` on the stick. |

## Building an image (macOS host, today)

```
cargo build --release -p prepstick-launcher          # ui/dist must be built first
scripts/fetch-engine.sh macos-arm64                  # into dev-stick/, if not already there
scripts/make-stick.sh --out /tmp/prepstick-image     # add --link-models for a quick local test image
```

Verified on 2026-11-05: the image built in 7 s with `--link-models` (2.6 GB, 36 files), `shasum -c SHA256SUMS` passed, the bundle signature verified, and running `Prep Stick.app/Contents/MacOS/prepstick --no-browser` from the image found the stick root, verified the model hash, and started `llama-server` from inside the bundle (ready in 3.8 s).

Linux and Windows sections of `make-stick.sh` run when their binaries are passed (`--bin-linux`, `--bin-windows`) and the engines exist under `--engines`. They have not run yet because no Linux or Windows launcher binary exists. Their gaps are marked `TODO(...)` in the script:

- `TODO(vcruntime)`: Windows engine folders need `MSVCP140.dll`, `VCRUNTIME140.dll`, `VCRUNTIME140_1.dll` (app-local copies from the VC++ redistributable) in `packaging/windows/vcruntime/`.
- `TODO(signing)`: Authenticode for `Start Prep Stick.exe` and every engine `.exe`/`.dll`.
- `TODO(appimage)`: the second Linux option.
- `TODO(libgomp)`: release CI should pass `--libgomp` to `fetch-engine.sh`.

### Copying onto a stick

Format the stick exFAT, label `PREPSTICK`, then copy. On macOS, copy without extended attributes and clean up AppleDouble files, or exFAT gets a `._` file next to every file that had an xattr:

```
cp -RX /tmp/prepstick-image/. /Volumes/PREPSTICK/
dot_clean -m /Volumes/PREPSTICK
cd /Volumes/PREPSTICK && shasum -a 256 -c SHA256SUMS --quiet
```

`make-stick.sh` already strips xattrs (`xattr -cr`) and deletes `._*` and `.DS_Store` from the image. Running the app bundle from exFAT has not been tested yet (plan, Phase 1).

## Linux launcher details

- Works as `bash /media/$USER/PREPSTICK/start-linux.sh`, as `sh ...` (re-executes itself under bash), and by double-click.
- The copy goes to a temp folder, then is renamed into place, so a half-finished copy is never run. A stamp of file names and sizes triggers a fresh copy when the stick's files change.
- `PREPSTICK_CACHE=/path` moves the copy for systems whose home folder is also noexec.
- Errors show in a zenity, kdialog, or notify-send window when there is no terminal, and are logged to `~/.cache/prepstick/start-linux.log`.
- Tested in an Ubuntu 24.04 container with the stick on a `noexec` tmpfs: running the engine straight from the stick failed with `Permission denied`; the script copied once, passed `--stick-root` and extra args through, and skipped the copy on the second run.

**Launcher contract note:** `StickPaths::engine_candidates` lists `bin/linux-x64/engine-<slug>/llama-server` on the stick before `engine-<slug>/` next to the executable. On a noexec stick the first candidate exists but cannot run. The launcher must skip candidates that fail `access(X_OK)` (which fails on noexec mounts) or try the next one on `EACCES`.

## AppImage

TODO. An AppImage would give Linux users a single double-clickable file. It does not remove the noexec problem (an AppImage on a noexec stick cannot run either), so `start-linux.sh` stays the primary path. Building one needs `appimagetool` and a desktop file and icon; deferred until the launcher runs on Linux.

## cargo-dist

cargo-dist builds per-target release binaries in GitHub Actions and wraps them in installers (shell and PowerShell install scripts, MSI, Homebrew, npm), plus a GitHub Release. Prep Stick ships none of those: the product is a folder tree on a USB stick with a macOS app bundle, two sidecar engines per OS, multi-GB models, and launchers that must not install anything, so cargo-dist's installers and release flow do not fit, and its build matrix is the only part we would use. Recommendation: do not adopt cargo-dist; keep a plain GitHub Actions matrix (`.github/workflows/release.yml`) feeding `scripts/make-stick.sh`. Record: `docs/decisions/2026-11-05-no-cargo-dist.md`.

## CI

- `.github/workflows/ci.yml`: on ubuntu, macOS, and Windows runners, builds the UI (`npm ci && npm run build`, before cargo, because the server embeds `ui/dist`), then `cargo fmt --check`, clippy with `-D warnings`, and `cargo test --workspace`. A `deny` job runs cargo-deny. A `scripts` job runs `bash -n` and shellcheck on the shell scripts.
- `deny.toml`: bans `rustls`, `native-tls`, `openssl`, `openssl-sys`, `hyper-tls`, `hyper-rustls`, `tokio-rustls`, `tokio-native-tls`; allows only the licenses found in the tree (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, Unlicense, BSL-1.0, MPL-2.0 for `option-ext`). `cargo deny check` passed locally on 2026-11-05. One transitive advisory: `ttf-parser` is unmaintained (RUSTSEC-2026-0192, via `pdf-extract` → `lopdf`); it is not CI-blocking because `unmaintained = "workspace"`.
- `.github/workflows/release.yml`: skeleton. Builds the launcher for Windows x64, Linux x64 (on ubuntu-22.04 for an older glibc), and macOS arm64 and x86_64; Authenticode signing runs only when `AZURE_TENANT_ID` is set; Developer ID import and notarization run only when `APPLE_CERT_P12` / `APPLE_ID` are set. Marked TODO: it has never run, and models are not available to CI yet.
- Both workflows pass `actionlint` and parse as YAML. Neither has run on GitHub (no remote yet).
