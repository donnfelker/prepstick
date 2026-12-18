#!/usr/bin/env bash
# Make or add to a local dev-stick/ to run the app from source: the folder layout of a
# real stick, with only what you ask for. dev-stick/ is in .gitignore; never commit it.
# Guide: docs/dev-stick.md.
#
# Usage:
#   scripts/make-dev-stick.sh [--out DIR] [--model scout|ranger] [--hybrid] [--pack DIR]...
#
#   --out DIR     default: dev-stick
#   --model M     add a chat model: scout (Qwen3.5 4B, 2.7 GB) or ranger (Qwen3.5 9B,
#                 5.7 GB). Repeatable. Also downloads the llama.cpp engine for this
#                 computer. Without it the stick runs library only.
#   --hybrid      add the embedding model (37 MB) and library vectors, for hybrid search
#                 (keywords plus meaning). Also downloads the engine.
#   --pack DIR    build library/ from this pack folder; repeatable. This replaces the
#                 library/ already in DIR. Without --pack, a DIR with no library gets the
#                 seed pack (fixtures/library/seed, 6 pages, no download). How to make the
#                 Essentials pack: docs/library-sources.md.
#
# The script only adds. It keeps the library, models, engine and data/ (your chats and
# settings) already in DIR, and lists models in models/manifest.json without removing any.
# Run it again with more options to add more.
#
# Downloads come from Hugging Face (models) and the llama.cpp GitHub releases (engine),
# each checked against the SHA-256 in packaging/models/manifest.json or
# scripts/engine-assets.sha256. The app itself never downloads anything.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
OUT="$ROOT/dev-stick"
MODEL_IDS=()
HYBRID=0
PACKS=()

die() { echo "make-dev-stick: $*" >&2; exit 1; }
log() { echo "$*" >&2; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --model)
      case "$2" in
        scout) MODEL_IDS+=(qwen3.5-4b-q4_k_m) ;;
        ranger) MODEL_IDS+=(qwen3.5-9b-q4_k_m) ;;
        *) die "--model must be scout or ranger" ;;
      esac
      shift 2 ;;
    --hybrid) HYBRID=1; shift ;;
    --pack) PACKS+=("$(cd "$2" && pwd)"); shift 2 ;;
    -h|--help) sed -n '2,27p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option: $1 (try --help)" ;;
  esac
done
command -v python3 >/dev/null || die "python3 is needed"
command -v cargo >/dev/null || die "cargo is needed (https://rustup.rs; the repo pins the toolchain)"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"

# ---- Engine folder for this computer ----
ENGINE_TARGET=""; ENGINE_DIR=""
case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) ENGINE_TARGET=macos-arm64; ENGINE_DIR="$OUT/bin/macos/engine-metal" ;;
  Darwin/x86_64) ENGINE_TARGET=macos-x64; ENGINE_DIR="$OUT/bin/macos/engine-metal" ;;
  Linux/x86_64) ENGINE_TARGET=linux-cpu; ENGINE_DIR="$OUT/bin/linux-x64/engine-cpu" ;;
  *) if [[ ${#MODEL_IDS[@]} -gt 0 || "$HYBRID" == 1 ]]; then
       die "no engine build for $(uname -s) $(uname -m) in this script; leave out --model and --hybrid for a library-only stick"
     fi ;;
esac

# ---- Library ----
log "-- library"
(cd "$ROOT" && cargo build --release -q -p library-build)
LB="$ROOT/target/release/library-build"
if [[ ${#PACKS[@]} -gt 0 ]]; then
  log "   building library/ from ${PACKS[*]} (replaces the library/ in $OUT)"
  rm -rf "$OUT/library"
  "$LB" build --out "$OUT/library" --no-article-copies "${PACKS[@]}"
elif [[ -d "$OUT/library/index" ]]; then
  log "   keeping $OUT/library (--pack builds a new one)"
else
  "$LB" build --out "$OUT/library" --no-article-copies "$ROOT/fixtures/library/seed"
fi
# The danger list for the answer self-check, cut to the passages in this library.
python3 "$HERE/stick-hazards.py" "$ROOT/tools/library-build/data/hazards.json" "$OUT/library" >&2

# ---- Models ----
# models/manifest.json is the one already there (or a new one with no models), plus what
# was asked for, taken from the release manifest without vision projectors or the speech
# model. New files are downloaded into models/.fetch/ and moved in once checked, so a
# failed download never leaves a manifest that lists a missing file.
log "-- models"
mkdir -p "$OUT/models"
stage="$OUT/models/.fetch"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
python3 - "$ROOT/packaging/models/manifest.json" "$OUT/models/manifest.json" "$work" "$HYBRID" \
  ${MODEL_IDS[@]+"${MODEL_IDS[@]}"} <<'PY'
import json, os, sys
release_path, current_path, work, hybrid, wanted = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4] == "1", sys.argv[5:]
release = json.load(open(release_path))
if os.path.exists(current_path):
    current = json.load(open(current_path))
else:
    current = {"version": release["version"], "repair_url": release["repair_url"], "models": []}
add = {"version": release["version"], "repair_url": release["repair_url"], "models": []}
have = {e["id"] for e in current["models"]}
for e in release["models"]:
    if e["id"] in wanted and e["id"] not in have:
        e = dict(e)
        e.pop("mmproj", None)
        current["models"].append(e)
        add["models"].append(e)
if hybrid and not current.get("embedding"):
    current["embedding"] = add["embedding"] = release["embedding"]
for e in current["models"]:
    print(f"   {e['id']} ({e.get('display_name', e['id'])})", file=sys.stderr)
if not current["models"]:
    print("   no chat model: the stick runs library only", file=sys.stderr)
if current.get("embedding"):
    print(f"   {current['embedding']['id']} (embedding model for hybrid search)", file=sys.stderr)
json.dump(current, open(os.path.join(work, "manifest.json"), "w"), indent=2)
files = [e["file"] for e in add["models"]] + ([add["embedding"]["file"]] if add.get("embedding") else [])
if files:
    json.dump(add, open(os.path.join(work, "add.json"), "w"), indent=2)
open(os.path.join(work, "add-files.txt"), "w").write("".join(f + "\n" for f in files))
PY
if [[ -f "$work/add.json" ]]; then
  mkdir -p "$stage"
  # A file already in models/ is checked in place of a download.
  while IFS= read -r f; do
    [[ -f "$OUT/models/$f" && ! -f "$stage/$f" ]] && { ln "$OUT/models/$f" "$stage/$f" 2>/dev/null || true; }
  done < "$work/add-files.txt"
  "$HERE/fetch-models.sh" --manifest "$work/add.json" --out "$stage"
  while IFS= read -r f; do mv -f "$stage/$f" "$OUT/models/$f"; done < "$work/add-files.txt"
  rm -rf "$stage"
fi
cp "$work/manifest.json" "$OUT/models/manifest.json.tmp"
mv "$OUT/models/manifest.json.tmp" "$OUT/models/manifest.json"

# ---- Engine (when the manifest lists a chat or embedding model) ----
if python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); sys.exit(0 if m["models"] or m.get("embedding") else 1)' "$OUT/models/manifest.json"; then
  [[ -n "$ENGINE_TARGET" ]] || die "models/manifest.json lists models, but this script has no engine build for $(uname -s) $(uname -m)"
else
  ENGINE_TARGET=""
fi
if [[ -n "$ENGINE_TARGET" ]]; then
  log "-- engine ($ENGINE_TARGET)"
  if [[ -x "$ENGINE_DIR/llama-server" ]]; then
    log "   keeping $ENGINE_DIR (delete it to fetch it again)"
  else
    "$HERE/fetch-engine.sh" --out "$OUT" "$ENGINE_TARGET"
    if [[ "$ENGINE_TARGET" == macos-x64 ]]; then
      # fetch-engine.sh stages the Intel build for a universal binary; the launcher
      # reads bin/macos/engine-metal/.
      mkdir -p "$(dirname "$ENGINE_DIR")"
      mv "$OUT/bin/macos-x64/engine-metal" "$ENGINE_DIR"
      rmdir "$OUT/bin/macos-x64" 2>/dev/null || true
    fi
  fi
  if [[ "$ENGINE_TARGET" == linux-cpu ]] \
    && ! { ldconfig -p 2>/dev/null || /sbin/ldconfig -p 2>/dev/null; } | grep -q 'libgomp\.so\.1'; then
    log "   note: libgomp.so.1 (GCC OpenMP runtime) was not found; install libgomp1 if the engine will not start"
  fi
fi

# ---- Library vectors for hybrid search ----
if python3 -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1])).get("embedding") else 1)' "$OUT/models/manifest.json"; then
  log "-- library vectors"
  embed_file="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["embedding"]["file"])' "$OUT/models/manifest.json")"
  embed_id="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["embedding"]["id"])' "$OUT/models/manifest.json")"
  for index in "$OUT"/library/index/*.sqlite; do
    vec="${index%.sqlite}.vectors.bin"
    if [[ -f "$vec" && "$vec" -nt "$index" ]]; then
      log "   keeping $(basename "$vec")"
      continue
    fi
    "$LB" embed --index "$index" --out "$vec" --engine "$ENGINE_DIR/llama-server" \
      --model-file "$OUT/models/$embed_file" --model-id "$embed_id" \
      --query-prefix "Represent this sentence for searching relevant passages: " >&2
  done
fi

cat >&2 <<EOF

Done: $OUT
Next (docs/dev-stick.md):
  (cd ui && npm install && npm run build)
  cargo run -p prepstick-launcher -- --stick-root "$OUT"
EOF
