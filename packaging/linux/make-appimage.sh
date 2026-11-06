#!/usr/bin/env bash
# Build Prep_Stick.AppImage, the second Linux option next to start-linux.sh.
#
# The AppImage holds only the launcher (prepstick). It finds the stick from its own
# location ($APPIMAGE, set by the AppImage runtime) and uses the engine folders on the
# stick (bin/linux-x64/engine-*). That keeps it small (about 4 MB). An AppImage on a
# noexec stick cannot run at all, so start-linux.sh stays the main path (docs/packaging.md).
#
# Usage (on x86_64 Linux, or in an x86_64 container):
#   packaging/linux/make-appimage.sh --bin PATH/TO/prepstick --version X.Y.Z --out FILE
#
# Downloads two pinned tools into spike/downloads/ (build time only, checked by SHA-256):
#   appimagetool 1.9.1 and the AppImage type2 runtime 20251108 (static; it needs fusermount
#   on the host, not libfuse2). Needs: curl, file, and (inside a container) no FUSE, because
#   appimagetool is run with APPIMAGE_EXTRACT_AND_RUN=1.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PKG="$(cd "$HERE/.." && pwd)"
ROOT="$(cd "$PKG/.." && pwd)"
CACHE="$ROOT/spike/downloads"
BIN=""; VERSION=""; OUT=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin) BIN="$2"; shift 2 ;;
    --version) VERSION="$2"; shift 2 ;;
    --out) OUT="$2"; shift 2 ;;
    -h|--help) sed -n '2,16p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done
[[ -n "$BIN" && -n "$VERSION" && -n "$OUT" ]] || { echo "--bin, --version and --out are required" >&2; exit 2; }
[[ "$(uname -s)-$(uname -m)" == Linux-x86_64 ]] || { echo "make-appimage.sh runs on x86_64 Linux (use an x86_64 container on other hosts)" >&2; exit 1; }
file -b "$BIN" | grep -q 'ELF 64-bit.*x86-64' || { echo "$BIN is not an x86_64 Linux binary" >&2; exit 1; }

TOOL="appimagetool-1.9.1-x86_64.AppImage"
TOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
TOOL_SHA="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
RUNTIME="appimage-runtime-20251108-x86_64"
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
RUNTIME_SHA="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"

sha256() { sha256sum "$1" | cut -d' ' -f1; }
fetch() { # name url sha
  local f="$CACHE/$1"
  mkdir -p "$CACHE"
  if [[ ! -f "$f" ]]; then
    echo "   downloading $1" >&2
    curl -fL --retry 3 -o "$f.part" "$2"; mv "$f.part" "$f"
  fi
  [[ "$(sha256 "$f")" == "$3" ]] || { echo "SHA-256 mismatch for $1" >&2; exit 1; }
  echo "$f"
}
cached_tool="$(fetch "$TOOL" "$TOOL_URL" "$TOOL_SHA")"
runtime="$(fetch "$RUNTIME" "$RUNTIME_URL" "$RUNTIME_SHA")"

work="$(mktemp -d "${TMPDIR:-/tmp}/prepstick-appimage.XXXXXX")"
trap 'rm -rf "$work"' EXIT
# Run a copy with the AppImage magic bytes (offset 8, "AI" 0x02) zeroed: under qemu
# binfmt emulation (an x86_64 container on an arm64 host) the magic makes the kernel
# refuse the file ("Exec format error"). The runtime does not need them.
tool="$work/appimagetool"
cp "$cached_tool" "$tool"; chmod 755 "$tool"
printf '\0\0\0' | dd of="$tool" bs=1 seek=8 count=3 conv=notrunc 2>/dev/null
APPDIR="$work/PrepStick.AppDir"
mkdir -p "$APPDIR/usr/bin"
cp "$BIN" "$APPDIR/usr/bin/prepstick"; chmod 755 "$APPDIR/usr/bin/prepstick"
cp "$HERE/AppRun" "$APPDIR/AppRun"; chmod 755 "$APPDIR/AppRun"
cp "$HERE/prepstick.desktop" "$APPDIR/prepstick.desktop"
cp "$PKG/icons/prepstick-256.png" "$APPDIR/prepstick.png"
ln -s prepstick.png "$APPDIR/.DirIcon"

mkdir -p "$(dirname "$OUT")"
# --no-appstream: no AppStream metadata (it would want a network-checked metainfo file).
ARCH=x86_64 VERSION="$VERSION" APPIMAGE_EXTRACT_AND_RUN=1 \
  "$tool" --no-appstream --runtime-file "$runtime" "$APPDIR" "$OUT" >&2
chmod 755 "$OUT"
echo "built $OUT ($(du -h "$OUT" | cut -f1))" >&2
