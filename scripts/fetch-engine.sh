#!/usr/bin/env bash
# Download official llama.cpp release archives and lay out engine folders the way the
# stick expects: <out>/bin/<platform>/engine-<backend>/ with real files only (exFAT has
# no symlinks). Dev and build-machine tool; the shipped product never downloads anything.
#
# Usage:
#   scripts/fetch-engine.sh [--out DIR] [--tag TAG] [--libgomp FILE] [--linux-lib FILE]... TARGET...
#
# TARGET is one of:
#   macos-arm64     -> bin/macos/engine-metal/          (Metal)
#   macos-x64       -> bin/macos-x64/engine-metal/      (Intel, CPU + Accelerate; staging for lipo)
#   windows-cpu     -> bin/windows-x64/engine-cpu/
#   windows-vulkan  -> bin/windows-x64/engine-vulkan/
#   linux-cpu       -> bin/linux-x64/engine-cpu/
#   linux-vulkan    -> bin/linux-x64/engine-vulkan/
#   all             -> every target above
#
# The CPU archives load the best ggml-cpu-<microarch> library at runtime, so one build serves
# AVX2 and baseline hosts. It goes in one engine-cpu/ folder, which the launcher accepts for
# both CPU backends (crates/launcher/src/backend.rs, SHARED_CPU_FOLDER; see
# docs/decisions/2026-11-05-single-cpu-engine-folder.md).
#
# --libgomp FILE copies FILE (libgomp.so.1, GCC OpenMP runtime) into each Linux engine folder.
# The Linux archives need it and minimal installs lack it; RUNPATH=$ORIGIN finds it there.
# One way to get it: `docker run --rm -v "$PWD:/o" ubuntu:22.04 sh -c 'apt-get update && \
#   apt-get install -y libgomp1 && cp -L /usr/lib/x86_64-linux-gnu/libgomp.so.1 /o/'`
#
# --linux-lib FILE (repeatable) copies any other library into each Linux engine folder under
# its own name. Used for libssl.so.3 and libcrypto.so.3 (OpenSSL 3, from Ubuntu 22.04
# libssl3), which the official build links and minimal Debian 12 installs lack
# (docs/decisions/2026-11-05-linux-engine-openssl.md).
#
# Defaults: --out dev-stick, --tag from scripts/engine-version.txt.
# Archives are cached in spike/downloads/ and checked against scripts/engine-assets.sha256.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/.." && pwd)"
OUT="$REPO_ROOT/dev-stick"
TAG="$(tr -d '[:space:]' < "$HERE/engine-version.txt")"
CACHE="$REPO_ROOT/spike/downloads"
TARGETS=()
LIBGOMP=""
LINUX_LIBS=()

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --tag) TAG="$2"; shift 2 ;;
    --libgomp) LIBGOMP="$2"; shift 2 ;;
    --linux-lib) LINUX_LIBS+=("$2"); shift 2 ;;
    -h|--help) sed -n '2,34p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    all) TARGETS+=(macos-arm64 macos-x64 windows-cpu windows-vulkan linux-cpu linux-vulkan); shift ;;
    *) TARGETS+=("$1"); shift ;;
  esac
done
[[ ${#TARGETS[@]} -gt 0 ]] || { echo "no TARGET given (try --help)" >&2; exit 2; }
mkdir -p "$CACHE"

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

fetch() { # asset -> path of cached archive
  local asset="$1" file="$CACHE/$1"
  if [[ ! -f "$file" ]]; then
    echo "   downloading $asset" >&2
    curl -fL --retry 3 -o "$file.part" "https://github.com/ggml-org/llama.cpp/releases/download/$TAG/$asset"
    mv "$file.part" "$file"
  fi
  local want
  want="$(awk -v a="$asset" '$2==a{print $1}' "$HERE/engine-assets.sha256")"
  if [[ -n "$want" ]]; then
    [[ "$(sha256 "$file")" == "$want" ]] || { echo "SHA-256 mismatch for $asset" >&2; exit 1; }
  else
    echo "   warning: no pinned SHA-256 for $asset (add it to scripts/engine-assets.sha256)" >&2
  fi
  echo "$file"
}

# Copy what llama-server and llama-bench need from an extracted release folder into dest.
# Libraries are copied under their SONAME (.so.0 / .0.dylib) as real files; the unversioned
# and fully versioned symlink names are dropped. Other tools (llama-cli, llama-connect, ...)
# and their *-impl libraries are left out.
install_engine() {
  local src="$1" dest="$2"
  rm -rf "$dest"; mkdir -p "$dest"
  local f name
  for f in "$src"/*; do
    name="$(basename "$f")"
    case "$name" in
      llama-server|llama-server.exe|llama-bench|llama-bench.exe|LICENSE|LICENSE-*) ;;
      *-impl.dll|*-impl.so|*-impl.dylib)
        case "$name" in libllama-server-impl.*|llama-server-impl.*|libllama-bench-impl.*|llama-bench-impl.*) ;; *) continue ;; esac ;;
      *.dll) ;;
      *.so.[0-9]|*.so.[0-9][0-9]) ;;                          # SONAME: keep
      *.so.*.*) continue ;;                                     # libfoo.so.0.9.0: content lands under the SONAME
      *.[0-9]*.[0-9]*.[0-9]*.dylib) continue ;;                 # libfoo.0.29.0.dylib: content lands under .0.dylib
      *.[0-9].dylib|*.[0-9][0-9].dylib) ;;                      # libfoo.0.dylib: keep
      *.so|*.dylib) [[ -L "$f" ]] && continue ;;                # unversioned link: drop; real file (backend plugin): keep
      *) continue ;;
    esac
    cp -L "$f" "$dest/$name"
  done
  chmod +x "$dest"/llama-server* "$dest"/llama-bench* 2>/dev/null || true
  echo "   -> $dest ($(du -sh "$dest" | cut -f1))" >&2
}

EXTRACT_TMP=""
SRC=""
extract() { # archive -> sets EXTRACT_TMP (temp dir) and SRC (folder holding the files)
  local archive="$1"
  EXTRACT_TMP="$(mktemp -d "${TMPDIR:-/tmp}/prepstick-engine.XXXXXX")"
  case "$archive" in
    *.zip) unzip -q "$archive" -d "$EXTRACT_TMP" ;;
    *) tar xzf "$archive" -C "$EXTRACT_TMP" ;;
  esac
  # tarballs have a llama-<tag>/ folder, zips are flat
  if [[ -d "$EXTRACT_TMP/llama-$TAG" ]]; then SRC="$EXTRACT_TMP/llama-$TAG"; else SRC="$EXTRACT_TMP"; fi
}

for t in "${TARGETS[@]}"; do
  echo "== $t ($TAG)" >&2
  case "$t" in
    macos-arm64)    a="llama-$TAG-bin-macos-arm64.tar.gz";        dests=("bin/macos/engine-metal") ;;
    macos-x64)      a="llama-$TAG-bin-macos-x64.tar.gz";          dests=("bin/macos-x64/engine-metal") ;;
    windows-cpu)    a="llama-$TAG-bin-win-cpu-x64.zip";           dests=("bin/windows-x64/engine-cpu") ;;
    windows-vulkan) a="llama-$TAG-bin-win-vulkan-x64.zip";        dests=("bin/windows-x64/engine-vulkan") ;;
    linux-cpu)      a="llama-$TAG-bin-ubuntu-x64.tar.gz";         dests=("bin/linux-x64/engine-cpu") ;;
    linux-vulkan)   a="llama-$TAG-bin-ubuntu-vulkan-x64.tar.gz";  dests=("bin/linux-x64/engine-vulkan") ;;
    *) echo "unknown target: $t" >&2; exit 2 ;;
  esac
  archive="$(fetch "$a")"
  extract "$archive"
  for d in "${dests[@]}"; do
    install_engine "$SRC" "$OUT/$d"
    if [[ "$t" == linux-* ]]; then
      if [[ -n "$LIBGOMP" ]]; then cp -L "$LIBGOMP" "$OUT/$d/libgomp.so.1"
      else echo "   warning: no --libgomp given; $d needs libgomp.so.1 from the host" >&2; fi
      for lib in ${LINUX_LIBS[@]+"${LINUX_LIBS[@]}"}; do cp -L "$lib" "$OUT/$d/$(basename "$lib")"; done
    fi
  done
  case "$EXTRACT_TMP" in */prepstick-engine.*) rm -rf "$EXTRACT_TMP" ;; esac
done

if [[ " ${TARGETS[*]} " == *" windows-"* ]]; then
  cat >&2 <<'NOTE'
note: the Windows engine needs the Visual C++ runtime (MSVCP140.dll, VCRUNTIME140.dll,
      VCRUNTIME140_1.dll), which the llama.cpp zip does not include. make-stick copies
      them next to llama-server.exe from packaging/windows/vcruntime/ when present.
NOTE
fi
