#!/usr/bin/env bash
# Get whisper.cpp's whisper-server (the speech engine for voice input) and lay it out the way
# the stick expects: <out>/bin/<platform>/engine-speech/ with real files only (exFAT has no
# symlinks). Dev and build-machine tool; the shipped product never downloads anything.
# Records: docs/decisions/2026-11-14-speech-engine.md, 2026-11-14-speech-sidecar-lockdown.md.
#
# Usage:
#   scripts/fetch-speech.sh [--out DIR] [--tag TAG] [--libgomp FILE] TARGET...
#
# TARGET is one of:
#   macos        -> bin/macos/engine-speech/        built here from the pinned source: one
#                                                   static universal (arm64 + x86_64) binary,
#                                                   Metal library embedded. Needs macOS,
#                                                   Xcode command line tools and cmake.
#   windows-x64  -> bin/windows-x64/engine-speech/  official release zip (CPU, x64)
#   linux-x64    -> bin/linux-x64/engine-speech/    official release tarball (CPU, x86_64)
#   all          -> every target above (macos only when run on macOS)
#
# The Windows and Linux builds load the best ggml-cpu-<microarch> library at runtime, like
# the llama.cpp CPU builds. There is no GPU speech build for Windows or Linux: whisper base.en
# needs about 0.2 to 0.8 s per question on a CPU, and the official CUDA zips are 285 MB+.
#
# --libgomp FILE copies libgomp.so.1 into the Linux folder (ggml-cpu needs it; see
# scripts/fetch-engine.sh for where to get it). The Windows folder needs the Visual C++
# runtime plus VCOMP140.DLL (OpenMP); make-stick copies them from packaging/windows/vcruntime/
# (scripts/fetch-vcruntime.sh).
#
# Defaults: --out dev-stick, --tag from scripts/speech-version.txt.
# Archives are cached in spike/downloads/ and checked against scripts/speech-assets.sha256.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/.." && pwd)"
OUT="$REPO_ROOT/dev-stick"
TAG="$(tr -d '[:space:]' < "$HERE/speech-version.txt")"
CACHE="$REPO_ROOT/spike/downloads"
GH="https://github.com/ggml-org/whisper.cpp"
TARGETS=()
LIBGOMP=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --tag) TAG="$2"; shift 2 ;;
    --libgomp) LIBGOMP="$2"; shift 2 ;;
    -h|--help) sed -n '2,29p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    all)
      TARGETS+=(windows-x64 linux-x64)
      [[ "$(uname -s)" == Darwin ]] && TARGETS+=(macos)
      shift ;;
    *) TARGETS+=("$1"); shift ;;
  esac
done
[[ ${#TARGETS[@]} -gt 0 ]] || { echo "no TARGET given (try --help)" >&2; exit 2; }
mkdir -p "$CACHE"

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

fetch() { # cache-name url -> path of the checked archive
  local name="$1" url="$2" file="$CACHE/$1"
  if [[ ! -f "$file" ]]; then
    echo "   downloading $name" >&2
    curl -fL --retry 3 -o "$file.part" "$url"
    mv "$file.part" "$file"
  fi
  local want
  want="$(awk -v a="$name" '$2==a{print $1}' "$HERE/speech-assets.sha256")"
  [[ -n "$want" ]] || { echo "no pinned SHA-256 for $name (add it to scripts/speech-assets.sha256)" >&2; exit 1; }
  [[ "$(sha256 "$file")" == "$want" ]] || { echo "SHA-256 mismatch for $name" >&2; exit 1; }
  echo "$file"
}

new_tmp() { mktemp -d "${TMPDIR:-/tmp}/prepstick-speech.XXXXXX"; }
drop_tmp() { case "$1" in */prepstick-speech.*) rm -rf -- "$1" ;; esac; }

# Copy whisper-server and the libraries it loads from an extracted release folder. Shared
# libraries are copied under their SONAME as real files; other tools (whisper-cli, talk-llama,
# parakeet, tests) and SDL2 are left out.
install_release() {
  local src="$1" dest="$2"
  case "$dest" in */engine-speech) rm -rf -- "$dest" ;; esac
  mkdir -p "$dest"
  local f name
  for f in "$src"/*; do
    name="$(basename "$f")"
    case "$name" in
      whisper-server|whisper-server.exe|LICENSE) ;;
      whisper.dll|ggml.dll|ggml-base.dll|ggml-cpu-*.dll) ;;
      libwhisper.so.1|libggml.so.0|libggml-base.so.0) ;;
      libggml-cpu-*.so) ;;
      *) continue ;;
    esac
    cp -L "$f" "$dest/$name"
  done
  chmod +x "$dest"/whisper-server* 2>/dev/null || true
  echo "   -> $dest ($(du -sh "$dest" | cut -f1))" >&2
}

build_macos() {
  [[ "$(uname -s)" == Darwin ]] || { echo "the macos target builds from source and needs macOS" >&2; exit 1; }
  command -v cmake >/dev/null || { echo "cmake is required (brew install cmake)" >&2; exit 1; }
  local archive tmp src dest="$OUT/bin/macos/engine-speech"
  archive="$(fetch "whisper.cpp-$TAG.tar.gz" "$GH/archive/refs/tags/$TAG.tar.gz")"
  tmp="$(new_tmp)"
  tar xzf "$archive" -C "$tmp"
  src="$tmp/whisper.cpp-$TAG"
  # Static (one file, no dylibs to sign or find), Metal shaders embedded, no SDL, no curl,
  # generic CPU code (GGML_NATIVE off) so it runs on every Mac from macOS 13.3, like the engine.
  cmake -S "$src" -B "$tmp/build" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=ON -DWHISPER_BUILD_SERVER=ON \
    -DWHISPER_SDL2=OFF -DWHISPER_CURL=OFF -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON \
    -DGGML_NATIVE=OFF -DCMAKE_OSX_ARCHITECTURES="arm64;x86_64" -DCMAKE_OSX_DEPLOYMENT_TARGET=13.3 >&2
  cmake --build "$tmp/build" --config Release -j "$(sysctl -n hw.ncpu)" --target whisper-server >&2
  case "$dest" in */engine-speech) rm -rf -- "$dest" ;; esac
  mkdir -p "$dest"
  cp "$tmp/build/bin/whisper-server" "$dest/whisper-server"
  cp "$src/LICENSE" "$dest/LICENSE"
  chmod 755 "$dest/whisper-server"
  echo "   -> $dest ($(du -sh "$dest" | cut -f1), $(lipo -archs "$dest/whisper-server"))" >&2
  drop_tmp "$tmp"
}

for t in "${TARGETS[@]}"; do
  echo "== speech $t ($TAG)" >&2
  case "$t" in
    macos) build_macos ;;
    windows-x64)
      archive="$(fetch "whisper-$TAG-bin-x64.zip" "$GH/releases/download/$TAG/whisper-bin-x64.zip")"
      tmp="$(new_tmp)"; unzip -q "$archive" -d "$tmp"
      install_release "$tmp/Release" "$OUT/bin/windows-x64/engine-speech"
      drop_tmp "$tmp" ;;
    linux-x64)
      archive="$(fetch "whisper-$TAG-bin-ubuntu-x64.tar.gz" "$GH/releases/download/$TAG/whisper-bin-ubuntu-x64.tar.gz")"
      tmp="$(new_tmp)"; tar xzf "$archive" -C "$tmp"
      dest="$OUT/bin/linux-x64/engine-speech"
      install_release "$tmp/whisper-bin-ubuntu-x64" "$dest"
      if [[ -n "$LIBGOMP" ]]; then cp -L "$LIBGOMP" "$dest/libgomp.so.1"
      else echo "   warning: no --libgomp given; engine-speech needs libgomp.so.1 from the host" >&2; fi
      drop_tmp "$tmp" ;;
    *) echo "unknown target: $t" >&2; exit 2 ;;
  esac
done
