#!/usr/bin/env bash
# Assemble a Prep Stick image folder from build outputs. Copy the result onto an exFAT stick
# (volume label PREPSTICK), or image it for flashing.
#
# Layout (see docs/plans/2026-11-05-prep-stick-v1.md, "Proposed USB layout"):
#   Start Prep Stick.exe        Windows launcher (prepstick.exe, renamed)
#   Prep Stick.app/             macOS bundle (launcher + engine-metal inside Contents/MacOS)
#   start-linux.sh              Linux launcher
#   README.txt
#   bin/windows-x64/engine-*/   bin/linux-x64/{prepstick,VERSION,engine-*/}
#   models/manifest.json + *.gguf
#   library/  maps/  licenses/  data/
#   SHA256SUMS                  every file above, for checking a flashed stick
#
# The UI is embedded in the prepstick binary (rust-embed), so ui/dist is not copied.
#
# Usage:
#   scripts/make-stick.sh --out DIR [options]
#
# Launcher binaries (a platform is included only when its binary is given or found):
#   --bin-macos-arm64 PATH   default on Apple Silicon: target/release/prepstick
#   --bin-macos-x64 PATH     with both macOS binaries the app is universal (lipo)
#   --bin-linux PATH         default on Linux x86_64: target/release/prepstick
#   --bin-windows PATH       prepstick.exe (built on Windows or cross-compiled)
# Sources:
#   --engines DIR            folder holding bin/<platform>/engine-*/   (default: dev-stick)
#   --models DIR             folder holding manifest.json and the GGUFs (default: dev-stick/models)
#   --library DIR            default: dev-stick/library if it exists
#   --maps DIR               default: dev-stick/maps if it exists
#   --version X.Y.Z          default: [workspace.package] version in Cargo.toml
# Speed and checks:
#   --link-models            hard-link model files instead of copying (same disk only; for
#                            local test images, never for an image you flash)
#   --skip-verify            do not check model SHA-256 against the manifest
#   --no-sums                do not write SHA256SUMS
#   --sign IDENTITY          macOS codesign identity (default "-", ad hoc)
#   --force                  replace DIR if it already holds a stick image

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
PKG="$ROOT/packaging"

OUT=""; BIN_MAC_ARM=""; BIN_MAC_X64=""; BIN_LINUX=""; BIN_WIN=""
ENGINES="$ROOT/dev-stick"; MODELS="$ROOT/dev-stick/models"
LIBRARY=""; MAPS=""; VERSION=""
LINK_MODELS=0; VERIFY=1; SUMS=1; SIGN="-"; FORCE=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --bin-macos-arm64) BIN_MAC_ARM="$2"; shift 2 ;;
    --bin-macos-x64) BIN_MAC_X64="$2"; shift 2 ;;
    --bin-linux) BIN_LINUX="$2"; shift 2 ;;
    --bin-windows) BIN_WIN="$2"; shift 2 ;;
    --engines) ENGINES="$2"; shift 2 ;;
    --models) MODELS="$2"; shift 2 ;;
    --library) LIBRARY="$2"; shift 2 ;;
    --maps) MAPS="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --link-models) LINK_MODELS=1; shift ;;
    --skip-verify) VERIFY=0; shift ;;
    --no-sums) SUMS=0; shift ;;
    --sign) SIGN="$2"; shift 2 ;;
    --force) FORCE=1; shift ;;
    -h|--help) sed -n '2,41p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

[[ -n "$OUT" ]] || { echo "--out DIR is required (try --help)" >&2; exit 2; }
command -v python3 >/dev/null || { echo "python3 is required" >&2; exit 1; }

log() { echo "$*" >&2; }
die() { echo "error: $*" >&2; exit 1; }

HOST_OS="$(uname -s)"; HOST_ARCH="$(uname -m)"

# Host defaults for the launcher binary.
DEFAULT_BIN="$ROOT/target/release/prepstick"
if [[ "$HOST_OS" == Darwin && "$HOST_ARCH" == arm64 && -z "$BIN_MAC_ARM" && -f "$DEFAULT_BIN" ]]; then BIN_MAC_ARM="$DEFAULT_BIN"; fi
if [[ "$HOST_OS" == Darwin && "$HOST_ARCH" == x86_64 && -z "$BIN_MAC_X64" && -f "$DEFAULT_BIN" ]]; then BIN_MAC_X64="$DEFAULT_BIN"; fi
if [[ "$HOST_OS" == Linux && "$HOST_ARCH" == x86_64 && -z "$BIN_LINUX" && -f "$DEFAULT_BIN" ]]; then BIN_LINUX="$DEFAULT_BIN"; fi
[[ -n "$BIN_MAC_ARM$BIN_MAC_X64$BIN_LINUX$BIN_WIN" ]] || die "no launcher binary given or found at $DEFAULT_BIN. Build it: cargo build --release -p prepstick-launcher"
for b in "$BIN_MAC_ARM" "$BIN_MAC_X64" "$BIN_LINUX" "$BIN_WIN"; do
  [[ -z "$b" || -f "$b" ]] || die "binary not found: $b"
done

[[ -n "$VERSION" ]] || VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version *= *"\(.*\)"/\1/p;}' "$ROOT/Cargo.toml" | head -1)"
[[ -n "$VERSION" ]] || die "could not read the version from Cargo.toml; pass --version"
[[ -n "$LIBRARY" || ! -d "$ROOT/dev-stick/library" ]] || LIBRARY="$ROOT/dev-stick/library"
[[ -n "$MAPS" || ! -d "$ROOT/dev-stick/maps" ]] || MAPS="$ROOT/dev-stick/maps"
[[ -f "$MODELS/manifest.json" ]] || die "no manifest.json in $MODELS"

# ---- output folder ----
if [[ -e "$OUT" ]]; then
  if [[ -n "$(ls -A "$OUT" 2>/dev/null)" ]]; then
    [[ "$FORCE" == 1 ]] || die "$OUT is not empty (use --force to replace it)"
    [[ -f "$OUT/README.txt" && -d "$OUT/models" ]] || die "refusing to clear $OUT: it does not look like a stick image"
    find "$OUT" -mindepth 1 -maxdepth 1 -exec rm -rf -- {} +
  fi
fi
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
log "== Prep Stick $VERSION -> $OUT"

# Copy without extended attributes (macOS cp -X) so exFAT gets no ._ files.
CP=(cp); [[ "$HOST_OS" == Darwin ]] && CP=(cp -X)
copy_dir() { mkdir -p "$2"; "${CP[@]}" -R "$1/." "$2/"; }

# ---- common files ----
"${CP[@]}" "$PKG/README.txt" "$OUT/README.txt"
copy_dir "$PKG/licenses" "$OUT/licenses"
mkdir -p "$OUT/data"

# ---- models ----
log "-- models"
mkdir -p "$OUT/models"
"${CP[@]}" "$MODELS/manifest.json" "$OUT/models/manifest.json"
while IFS=$'\t' read -r file size sha; do
  src="$MODELS/$file"
  [[ -f "$src" ]] || die "manifest lists $file but $src is missing"
  actual_size="$(wc -c < "$src" | tr -d ' ')"
  [[ "$actual_size" == "$size" ]] || die "$file is $actual_size bytes, manifest says $size"
  if [[ "$VERIFY" == 1 ]]; then
    log "   checking SHA-256 of $file"
    if command -v sha256sum >/dev/null; then got="$(sha256sum "$src" | cut -d' ' -f1)"; else got="$(shasum -a 256 "$src" | cut -d' ' -f1)"; fi
    [[ "$got" == "$sha" ]] || die "$file SHA-256 is $got, manifest says $sha"
  fi
  if [[ "$LINK_MODELS" == 1 ]]; then
    ln "$src" "$OUT/models/$file" 2>/dev/null || { log "   hard link failed (different disk?), copying"; "${CP[@]}" "$src" "$OUT/models/$file"; }
  else
    "${CP[@]}" "$src" "$OUT/models/$file"
  fi
  log "   $file ($size bytes)"
done < <(python3 -c '
import json,sys
m=json.load(open(sys.argv[1]))
assert m.get("version")==1, "manifest version must be 1"
for e in m["models"]:
    print(e["file"], e["size_bytes"], e["sha256"], sep="\t")
' "$MODELS/manifest.json")

# ---- library and maps ----
if [[ -n "$LIBRARY" ]]; then log "-- library from $LIBRARY"; copy_dir "$LIBRARY" "$OUT/library"
else log "-- library: none yet (TODO: tools/library-build output)"; fi
if [[ -n "$MAPS" ]]; then log "-- maps from $MAPS"; copy_dir "$MAPS" "$OUT/maps"
else log "-- maps: none yet (Phase 3)"; fi

INCLUDED=()

# ---- macOS ----
if [[ -n "$BIN_MAC_ARM$BIN_MAC_X64" ]]; then
  log "-- macOS"
  [[ "$HOST_OS" == Darwin ]] || die "the macOS app can only be assembled on macOS (lipo, codesign)"
  ENG_ARM="$ENGINES/bin/macos/engine-metal"
  ENG_X64="$ENGINES/bin/macos-x64/engine-metal"
  args=(--out "$OUT" --version "$VERSION" --sign "$SIGN")
  if [[ -n "$BIN_MAC_ARM" ]]; then
    [[ -x "$ENG_ARM/llama-server" ]] || die "no arm64 engine at $ENG_ARM (scripts/fetch-engine.sh macos-arm64)"
    args+=(--bin-arm64 "$BIN_MAC_ARM" --engine-arm64 "$ENG_ARM")
  fi
  if [[ -n "$BIN_MAC_X64" ]]; then
    [[ -x "$ENG_X64/llama-server" ]] || die "no x86_64 engine at $ENG_X64 (scripts/fetch-engine.sh macos-x64)"
    args+=(--bin-x64 "$BIN_MAC_X64" --engine-x64 "$ENG_X64")
  fi
  "$PKG/macos/make-app.sh" "${args[@]}"
  INCLUDED+=(macos)
else
  log "-- macOS: skipped (no --bin-macos-arm64 / --bin-macos-x64)"
fi

# ---- Linux ----
if [[ -n "$BIN_LINUX" ]]; then
  log "-- Linux"
  file -b "$BIN_LINUX" | grep -q 'ELF 64-bit.*x86-64' || die "$BIN_LINUX is not an x86_64 Linux binary"
  L="$OUT/bin/linux-x64"; mkdir -p "$L"
  "${CP[@]}" "$BIN_LINUX" "$L/prepstick"; chmod 755 "$L/prepstick"
  printf '%s\n' "$VERSION" > "$L/VERSION"
  found=0
  for d in "$ENGINES"/bin/linux-x64/engine-*; do
    [[ -d "$d" ]] || continue
    copy_dir "$d" "$L/$(basename "$d")"; found=1
    [[ -f "$d/libgomp.so.1" ]] || log "   warning: $(basename "$d") has no libgomp.so.1 (scripts/fetch-engine.sh --libgomp)"
  done
  [[ "$found" == 1 ]] || die "no Linux engines under $ENGINES/bin/linux-x64 (scripts/fetch-engine.sh linux-cpu linux-vulkan)"
  "${CP[@]}" "$PKG/linux/start-linux.sh" "$OUT/start-linux.sh"; chmod 755 "$OUT/start-linux.sh"
  # TODO(appimage): add Prep_Stick.AppImage as the second Linux option (docs/packaging.md).
  INCLUDED+=(linux)
else
  log "-- Linux: skipped (no --bin-linux). TODO: build in CI (x86_64-unknown-linux-gnu) and pass it here."
fi

# ---- Windows ----
if [[ -n "$BIN_WIN" ]]; then
  log "-- Windows"
  file -b "$BIN_WIN" | grep -q 'PE32+' || die "$BIN_WIN is not a 64-bit Windows executable"
  W="$OUT/bin/windows-x64"; mkdir -p "$W"
  # The launcher sits at the root under a friendly name; paths.rs finds the stick from there.
  "${CP[@]}" "$BIN_WIN" "$OUT/Start Prep Stick.exe"
  found=0
  for d in "$ENGINES"/bin/windows-x64/engine-*; do
    [[ -d "$d" ]] || continue
    copy_dir "$d" "$W/$(basename "$d")"; found=1
    # llama-server needs the Visual C++ runtime, which the llama.cpp zips do not include.
    # TODO(vcruntime): fill packaging/windows/vcruntime/ from the VC++ redistributable
    # (app-local deployment) and confirm on a clean Windows 10 machine.
    if compgen -G "$PKG/windows/vcruntime/*.dll" >/dev/null; then
      "${CP[@]}" "$PKG"/windows/vcruntime/*.dll "$W/$(basename "$d")/"
    else
      log "   warning: no packaging/windows/vcruntime/*.dll; $(basename "$d") needs MSVCP140.dll and VCRUNTIME140*.dll on the host"
    fi
  done
  [[ "$found" == 1 ]] || die "no Windows engines under $ENGINES/bin/windows-x64 (scripts/fetch-engine.sh windows-cpu windows-vulkan)"
  # TODO(signing): Authenticode-sign "Start Prep Stick.exe" and every engine .exe/.dll (release.yml).
  INCLUDED+=(windows)
else
  log "-- Windows: skipped (no --bin-windows). TODO: build on windows-latest in CI and pass it here."
fi

# ---- clean up and checksums ----
find "$OUT" \( -name '._*' -o -name '.DS_Store' \) -delete
if [[ "$HOST_OS" == Darwin ]]; then
  xattr -cr "$OUT" 2>/dev/null || true
  [[ ! -d "$OUT/Prep Stick.app" ]] || codesign --verify --strict "$OUT/Prep Stick.app" || die "app signature broke after cleanup"
fi

if [[ "$SUMS" == 1 ]]; then
  log "-- SHA256SUMS"
  ( cd "$OUT"
    find . -type f ! -name SHA256SUMS ! -path './data/*' -print0 | LC_ALL=C sort -z | \
      if command -v sha256sum >/dev/null; then xargs -0 sha256sum; else xargs -0 shasum -a 256; fi
  ) > "$OUT/SHA256SUMS"
fi

log "== done: $(du -sh "$OUT" | cut -f1) in $OUT (platforms: ${INCLUDED[*]})"
log "   Copy to the stick with: cp -RX \"$OUT/.\" /Volumes/PREPSTICK/ && dot_clean -m /Volumes/PREPSTICK   (macOS)"
