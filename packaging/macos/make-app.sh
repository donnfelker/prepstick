#!/usr/bin/env bash
# Assemble "Prep Stick.app" for the stick root.
#
#   Prep Stick.app/Contents/Info.plist
#   Prep Stick.app/Contents/MacOS/prepstick              launcher (CFBundleExecutable)
#   Prep Stick.app/Contents/MacOS/engine-metal/          llama-server, llama-bench, dylibs
#   Prep Stick.app/Contents/MacOS/engine-speech/         whisper-server (voice input; one
#                                                        static universal binary, optional)
#   Prep Stick.app/Contents/Resources/engine/            engine LICENSE (non-code files)
#   Prep Stick.app/Contents/Resources/AppIcon.icns       icon
#
# Give one architecture, or both to get a universal (arm64 + x86_64) bundle. With both,
# every Mach-O file present in both engine folders is merged with `lipo -create`; files that
# exist in only one (libggml-metal.0.dylib is arm64 only) are copied as they are.
#
# Usage:
#   packaging/macos/make-app.sh --out DIR --version X.Y.Z
#       [--bin-arm64 PATH] [--bin-x64 PATH]
#       [--engine-arm64 DIR] [--engine-x64 DIR]
#       [--speech DIR]             folder with whisper-server (scripts/fetch-speech.sh macos)
#       [--sign IDENTITY]          default "-" (ad hoc). Pass a "Developer ID Application: ..."
#                                  identity for release builds; adds hardened runtime + timestamp.
#
# Example (dev, arm64 only):
#   packaging/macos/make-app.sh --out /tmp/stick --version 0.1.0 \
#     --bin-arm64 target/release/prepstick --engine-arm64 dev-stick/bin/macos/engine-metal
#
# Needs macOS (lipo, codesign, plutil). Copies with xattrs stripped so exFAT gets no ._ files.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT=""; VERSION=""; BIN_ARM=""; BIN_X64=""; ENG_ARM=""; ENG_X64=""; SPEECH=""; SIGN="-"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --bin-arm64) BIN_ARM="$2"; shift 2 ;;
    --bin-x64) BIN_X64="$2"; shift 2 ;;
    --engine-arm64) ENG_ARM="$2"; shift 2 ;;
    --engine-x64) ENG_X64="$2"; shift 2 ;;
    --speech) SPEECH="$2"; shift 2 ;;
    --sign) SIGN="$2"; shift 2 ;;
    -h|--help) sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

[[ "$(uname -s)" == "Darwin" ]] || { echo "make-app.sh needs macOS (lipo, codesign)" >&2; exit 1; }
[[ -n "$OUT" && -n "$VERSION" ]] || { echo "--out and --version are required" >&2; exit 2; }
[[ -n "$BIN_ARM$BIN_X64" ]] || { echo "give --bin-arm64 and/or --bin-x64" >&2; exit 2; }
[[ -n "$ENG_ARM$ENG_X64" ]] || { echo "give --engine-arm64 and/or --engine-x64" >&2; exit 2; }

APP="$OUT/Prep Stick.app"
MACOS="$APP/Contents/MacOS"
ENGINE="$MACOS/engine-metal"

case "$APP" in */"Prep Stick.app") rm -rf "$APP" ;; esac
mkdir -p "$ENGINE"

is_macho() { file -b "$1" | grep -q 'Mach-O'; }

# merge SRC_A SRC_B DEST: lipo if both exist and are Mach-O, else copy whichever exists.
merge() {
  local a="$1" b="$2" dest="$3"
  if [[ -n "$a" && -f "$a" && -n "$b" && -f "$b" ]] && is_macho "$a" && is_macho "$b"; then
    lipo -create "$a" "$b" -output "$dest"
  elif [[ -n "$a" && -f "$a" ]]; then
    cp -X "$a" "$dest"
  else
    cp -X "$b" "$dest"
  fi
  if is_macho "$dest"; then chmod 755 "$dest"; else chmod 644 "$dest"; fi
}

# Launcher
merge "$BIN_ARM" "$BIN_X64" "$MACOS/prepstick"
chmod 755 "$MACOS/prepstick"

# Engine: union of both folders' file names
names="$( { if [[ -n "$ENG_ARM" ]]; then ls "$ENG_ARM"; fi; if [[ -n "$ENG_X64" ]]; then ls "$ENG_X64"; fi; } | sort -u)"
# Only code goes in Contents/MacOS (codesign rejects other files there); LICENSE and other
# text files go to Contents/Resources/engine/.
RES="$APP/Contents/Resources/engine"
mkdir -p "$RES"
while IFS= read -r n; do
  [[ -n "$n" ]] || continue
  a="${ENG_ARM:+$ENG_ARM/$n}"; b="${ENG_X64:+$ENG_X64/$n}"
  probe="$a"; [[ -n "$probe" && -f "$probe" ]] || probe="$b"
  if is_macho "$probe"; then
    merge "$a" "$b" "$ENGINE/$n"
  else
    merge "$a" "$b" "$RES/$n"
  fi
done <<<"$names"

# Speech engine (voice input): code in Contents/MacOS/engine-speech/, its LICENSE beside
# the engine's in Resources.
SPEECH_DIR="$MACOS/engine-speech"
if [[ -n "$SPEECH" ]]; then
  [[ -x "$SPEECH/whisper-server" ]] || { echo "no whisper-server in $SPEECH" >&2; exit 1; }
  mkdir -p "$SPEECH_DIR"
  cp -X "$SPEECH/whisper-server" "$SPEECH_DIR/whisper-server"
  chmod 755 "$SPEECH_DIR/whisper-server"
  if [[ -f "$SPEECH/LICENSE" ]]; then cp -X "$SPEECH/LICENSE" "$RES/LICENSE-whisper.cpp"; fi
fi

# Icon (packaging/icons/make-icons.sh makes it from the SVG)
if [[ -f "$HERE/AppIcon.icns" ]]; then cp -X "$HERE/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"; fi

# Info.plist
sed "s/@VERSION@/$VERSION/g" "$HERE/Info.plist" > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" >/dev/null
printf 'APPL????' > "$APP/Contents/PkgInfo"

# Sign inside out: dylibs and helper executables, then the bundle.
# Ad hoc ("-") is enough to run locally; Developer ID + notarization is the release path
# (see .github/workflows/release.yml).
SIGN_ARGS=(--force --sign "$SIGN")
if [[ "$SIGN" != "-" ]]; then SIGN_ARGS+=(--options runtime --timestamp); fi
for f in "$ENGINE"/* "$SPEECH_DIR"/*; do
  [[ -f "$f" ]] || continue
  codesign "${SIGN_ARGS[@]}" "$f" 2>/dev/null
done
codesign "${SIGN_ARGS[@]}" "$APP" 2>/dev/null
codesign --verify --strict "$APP"

# No AppleDouble or Finder droppings in the bundle.
find "$APP" \( -name '._*' -o -name '.DS_Store' \) -delete

echo "built $APP" >&2
for f in "$MACOS/prepstick" "$ENGINE/llama-server" "$SPEECH_DIR/whisper-server"; do
  [[ -f "$f" ]] || continue
  echo "  $(basename "$f"): $(lipo -archs "$f")" >&2
done
