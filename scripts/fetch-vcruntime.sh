#!/usr/bin/env bash
# Fetch the Visual C++ runtime DLLs that the Windows llama.cpp engine imports
# (MSVCP140.dll, VCRUNTIME140.dll, VCRUNTIME140_1.dll) for app-local deployment next to
# llama-server.exe, plus VCOMP140.DLL (the MSVC OpenMP runtime), which the whisper.cpp
# speech engine's ggml-cpu DLLs import. See docs/decisions/2026-11-05-windows-vcruntime-app-local.md
# and docs/decisions/2026-11-14-speech-sidecar-lockdown.md.
#
# Source: Microsoft's own Visual Studio 2022 package "Microsoft.VC.14.44.17.14.CRT.Redist.X64.base"
# (from the VS 17.14 release channel manifest, https://aka.ms/vs/17/release/channel). It holds
# the VC\Redist\MSVC\14.44.35112\x64\Microsoft.VC143.CRT folder, which is the folder Microsoft
# documents for app-local deployment ("Redistributing Visual C++ files", learn.microsoft.com).
# VCOMP140.DLL comes from the same package's Microsoft.VC143.OpenMP folder.
# The DLLs are Authenticode-signed by Microsoft: do not re-sign them.
#
# On a Windows machine with Visual Studio or the Build Tools, the same files are in
# %VCToolsRedistDir%x64\Microsoft.VC143.CRT\ (release.yml copies them from there).
#
# Usage: scripts/fetch-vcruntime.sh [--out DIR]     default: packaging/windows/vcruntime
# Dev and build-machine tool; the shipped product never downloads anything.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$HERE/.." && pwd)"
OUT="$REPO_ROOT/packaging/windows/vcruntime"
CACHE="$REPO_ROOT/spike/downloads"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    -h|--help) sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

VSIX_NAME="Microsoft.VC.14.44.17.14.CRT.Redist.X64.base.vsix"
VSIX_URL="https://download.visualstudio.microsoft.com/download/pr/45d3b8dd-bced-4b37-9974-142f748d710c/4aaf54db0bfc9435f7c3660e1a00237a4b556042bfeea64bde44c2e0194e6ee5/$VSIX_NAME"
VSIX_SHA256="4aaf54db0bfc9435f7c3660e1a00237a4b556042bfeea64bde44c2e0194e6ee5"
REDIST_DIR="Contents/VC/Redist/MSVC/14.44.35112/x64"
# folder name sha256 (checked after extraction)
DLLS=(
  "Microsoft.VC143.CRT msvcp140.dll 0f885b509a685d2bbfa652fed26b5fb31d88fbdab0a978c641d1c7b8aa460aa9"
  "Microsoft.VC143.CRT vcruntime140.dll d5e4d9a3e835fa679450145d6a7d94e36573a509317111904d9b3712c30d9066"
  "Microsoft.VC143.CRT vcruntime140_1.dll 1f2d41c4aa5db0bc33ebf7b66d72943a817d7ce6cbe880502a9403823633093f"
  "Microsoft.VC143.OpenMP vcomp140.dll 55aba23cdcd6484fbb06f4155b8ca75adfce7a881f10afd0c49457165e677164"
)

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

mkdir -p "$CACHE" "$OUT"
vsix="$CACHE/$VSIX_NAME"
if [[ ! -f "$vsix" ]]; then
  echo "   downloading $VSIX_NAME" >&2
  curl -fL --retry 3 -o "$vsix.part" "$VSIX_URL"
  mv "$vsix.part" "$vsix"
fi
[[ "$(sha256 "$vsix")" == "$VSIX_SHA256" ]] || { echo "SHA-256 mismatch for $VSIX_NAME" >&2; exit 1; }

tmp="$(mktemp -d "${TMPDIR:-/tmp}/prepstick-vcrt.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
for entry in "${DLLS[@]}"; do
  read -r folder name want <<<"$entry"
  unzip -q -o -j "$vsix" "$REDIST_DIR/$folder/$name" -d "$tmp"
  [[ "$(sha256 "$tmp/$name")" == "$want" ]] || { echo "SHA-256 mismatch for $name" >&2; exit 1; }
  # Windows file names are case-insensitive; use the names the engine imports.
  case "$name" in
    msvcp140.dll) dest=MSVCP140.dll ;;
    vcruntime140.dll) dest=VCRUNTIME140.dll ;;
    vcruntime140_1.dll) dest=VCRUNTIME140_1.dll ;;
    vcomp140.dll) dest=VCOMP140.DLL ;;
  esac
  cp "$tmp/$name" "$OUT/$dest"
  echo "   $dest ($want)" >&2
done
echo "   -> $OUT (VC++ 14.44.35112, x64)" >&2
