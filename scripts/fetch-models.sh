#!/usr/bin/env bash
# Download the model files listed in a manifest and check size and SHA-256.
#
# Usage: scripts/fetch-models.sh [--manifest FILE] [--sources FILE] --out DIR
#   --manifest  default packaging/models/manifest.json (the release manifest)
#   --sources   default packaging/models/sources.txt (file name -> download URL)
#   --out       folder to fill: manifest.json plus every model file (existing files that
#               already match are kept, so a CI cache makes this fast)
#
# Build-machine tool. The shipped product never downloads anything.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
MANIFEST="$ROOT/packaging/models/manifest.json"
SOURCES="$ROOT/packaging/models/sources.txt"
OUT=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --manifest) MANIFEST="$2"; shift 2 ;;
    --sources) SOURCES="$2"; shift 2 ;;
    --out) OUT="$2"; shift 2 ;;
    -h|--help) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done
[[ -n "$OUT" ]] || { echo "--out DIR is required" >&2; exit 2; }
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

mkdir -p "$OUT"
cp "$MANIFEST" "$OUT/manifest.json"
while IFS=$'\t' read -r file size sha; do
  url="$(awk -v f="$file" '$1==f{print $2}' "$SOURCES")"
  [[ -n "$url" ]] || { echo "no download URL for $file in $SOURCES" >&2; exit 1; }
  dest="$OUT/$file"
  if [[ -f "$dest" && "$(wc -c < "$dest" | tr -d ' ')" == "$size" && "$(sha256 "$dest")" == "$sha" ]]; then
    echo "   $file: already here and verified" >&2; continue
  fi
  echo "   downloading $file ($size bytes)" >&2
  curl -fL --retry 5 --retry-delay 10 -C - -o "$dest.part" "$url"
  [[ "$(wc -c < "$dest.part" | tr -d ' ')" == "$size" ]] || { echo "$file: wrong size" >&2; exit 1; }
  [[ "$(sha256 "$dest.part")" == "$sha" ]] || { echo "$file: SHA-256 mismatch" >&2; exit 1; }
  mv "$dest.part" "$dest"
done < <(python3 -c '
import json,sys
m = json.load(open(sys.argv[1]))
files = m["models"] + [e["mmproj"] for e in m["models"] if e.get("mmproj")]
files += [m[k] for k in ("embedding", "speech") if m.get(k)]
for e in files:
    print(e["file"], e["size_bytes"], e["sha256"], sep="\t")
' "$MANIFEST")
echo "   -> $OUT" >&2
