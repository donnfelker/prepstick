#!/usr/bin/env bash
# Build the update files for one release: the full file and the add-on files, signed with
# every signing key and wrapped for every launcher key (docs/plans/2026-11-15-stick-updater.md,
# "Building and publishing"). Run on the release maintainer's own computer only: never in CI, which has
# no keys. Keys: docs/update-keys.md. Publishing: docs/download-page.md.
#
# Usage:
#   scripts/make-update.sh VERSION [options] [-- make-stick.sh options]
#
# Options:
#   --image DIR      a stick image already built for VERSION (make-stick.sh --out DIR).
#                    It must hold every add-on that earlier releases shipped. Without
#                    it, the image is built with make-stick.sh --require-all
#                    --include-pack wikipedia-full (an add-on pack, never in the full
#                    file; add --include-pack for other add-on packs after --) and the
#                    make-stick options given after --. The image's "Read Without the
#                    App" folder goes in the full file (component fallback) and each map
#                    region in maps/ but the world overview becomes an add-on
#                    (map-<region>). Each add-on pack's credits are in its own
#                    library/LICENSES-<pack>.md, which goes in its add-on only.
#   --with-books     also build the self-reliance book pack add-on (pack-self-reliance;
#                    make-stick.sh --include-pack self-reliance). Off until Donn's three
#                    calls on the pack are made (launch plan, "For Donn"), and never
#                    published before then.
#   --out DIR        output folder (default: ~/prepstick-updates/VERSION). Earlier
#                    releases' folders beside it are read: their release.json, so files
#                    they shipped that this release dropped are removed by the update,
#                    and their files/downloads.json, so an add-on published already under
#                    the same name is listed again, not built again (keep those folders).
#   --region-addons DIR
#                    map region add-ons to pack (map-build extract-region output), passed
#                    to make-stick.sh when it builds the image (repeatable). Default:
#                    tools/map-build/out/addons/maps. Every region in
#                    tools/map-build/regions.json must be there (or, with --image, in the
#                    image's maps/), so a release ships all the maps; build a missing one
#                    with map-build extract-region <id>.
#   --no-region-addons
#                    build without the map region add-ons (pilot files only)
#   --keys DIR       folder holding signing.keys and launcher.keys
#                    (default: $PREPSTICK_KEYS_DIR, else ~/.prepstick-keys)
#   --addon ID       build only this add-on (repeatable; default: every add-on in the image)
#   --no-addons      build the full file only
#   --required ID    put an optional component in the full file (repeatable)
#   --allow-missing-addon ID
#                    build although the image lacks this add-on (repeatable)
#   --rebuild-addon ID
#                    build this add-on again although an earlier release published it
#                    (after a key rotation; repeatable)
#   --allow-unvetted-vision
#                    pack vision projectors that have not passed the vision gate in
#                    evals/gate.json (pilot files only, never a file you publish).
#                    Chat models are never gated.
#
# After it: apply the full file to a fixture stick of every released version on each OS
# (docs/download-page.md, "Before publishing"), then upload.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"

die() { echo "error: $*" >&2; exit 1; }
log() { echo "$*" >&2; }

[[ $# -ge 1 && "$1" != -* ]] || { sed -n '2,/^set -euo pipefail/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 2; }
VERSION="$1"; shift
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "VERSION must look like 1.7.0"

IMAGE=""; OUT=""; WITH_BOOKS=""; KEYS="${PREPSTICK_KEYS_DIR:-$HOME/.prepstick-keys}"
NO_REGIONS=""; TOOL_ARGS=(); STICK_ARGS=(); REGION_ARGS=(); PACK_ARGS=(--include-pack wikipedia-full)
while [[ $# -gt 0 ]]; do
  case "$1" in
    --image) IMAGE="$2"; shift 2 ;;
    --out) OUT="$2"; shift 2 ;;
    --keys) KEYS="$2"; shift 2 ;;
    --region-addons) REGION_ARGS+=("$1" "$2"); shift 2 ;;
    --no-region-addons) NO_REGIONS=1; shift ;;
    --with-books) PACK_ARGS+=(--include-pack self-reliance); WITH_BOOKS=1; shift ;;
    --addon|--required|--allow-missing-addon|--rebuild-addon) TOOL_ARGS+=("$1" "$2"); shift 2 ;;
    --no-addons|--allow-unvetted-vision) TOOL_ARGS+=("$1"); shift ;;
    --) shift; STICK_ARGS=("$@"); break ;;
    -h|--help) sed -n '2,/^set -euo pipefail/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option: $1 (try --help)" ;;
  esac
done

for v in CI GITHUB_ACTIONS; do
  [[ -z "${!v:-}" || "${!v}" == false ]] || die "update files are built on Donn's computer only, never in CI ($v is set)"
done
[[ -f "$KEYS/signing.keys" && -f "$KEYS/launcher.keys" ]] \
  || die "no signing.keys and launcher.keys in $KEYS (docs/update-keys.md, \"Making the keys\")"

# Every catalog region must reach the release (all maps by default).
missing_regions() {
  local id
  for id in $(jq -r '.regions[].id' "$ROOT/tools/map-build/regions.json"); do
    local d hit=""
    for d in "$@"; do [[ ! -f "$d/region-$id.json" ]] || hit=1; done
    [[ -n "$hit" ]] || echo "$id"
  done
}
if [[ -n "$NO_REGIONS" ]]; then
  [[ ${#REGION_ARGS[@]} -eq 0 ]] || die "--no-region-addons and --region-addons together"
  log "warning: no map region add-ons (--no-region-addons): pilot files only, never a release you publish"
else
  if [[ -z "$IMAGE" ]]; then
    [[ ${#REGION_ARGS[@]} -gt 0 ]] || REGION_ARGS=(--region-addons "$ROOT/tools/map-build/out/addons/maps")
    dirs=(); for ((i = 1; i < ${#REGION_ARGS[@]}; i += 2)); do dirs+=("${REGION_ARGS[i]}"); done
    for d in "${dirs[@]}"; do [[ -d "$d" ]] || die "no map region add-ons in $d (build them with map-build extract-region <id>, or pass --no-region-addons)"; done
  else
    dirs=("$IMAGE/maps")
  fi
  missing="$(missing_regions "${dirs[@]}" | tr '\n' ' ')"
  [[ -z "$missing" ]] || die "map regions missing from ${dirs[*]}: $missing(build each with map-build extract-region <id>, or pass --no-region-addons)"
fi

[[ -n "$OUT" ]] || OUT="$HOME/prepstick-updates/$VERSION"
[[ ! -e "$OUT" || -z "$(ls -A "$OUT" 2>/dev/null)" ]] || die "$OUT is not empty; pick a new --out"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"

log "== building make-update"
cargo build --release --locked -p make-update --manifest-path "$ROOT/Cargo.toml" >&2
TOOL="$ROOT/target/release/make-update"

if [[ -z "$IMAGE" ]]; then
  IMAGE="$OUT/.image"
  log "== stick image (make-stick.sh --require-all ${PACK_ARGS[*]})"
  "$HERE/make-stick.sh" --out "$IMAGE" --require-all --version "$VERSION" \
    "${PACK_ARGS[@]}" \
    --make-update "$TOOL" ${REGION_ARGS[@]+"${REGION_ARGS[@]}"} ${STICK_ARGS[@]+"${STICK_ARGS[@]}"}
else
  [[ ${#STICK_ARGS[@]} -eq 0 ]] || die "make-stick options after -- need no --image"
  [[ ${#REGION_ARGS[@]} -eq 0 ]] || die "--region-addons builds the image; with --image, build it with make-stick.sh --region-addons"
  [[ -z "$WITH_BOOKS" ]] || die "--with-books builds the image; with --image, build it with make-stick.sh --include-pack self-reliance"
  [[ -f "$IMAGE/VERSION" ]] || die "$IMAGE has no VERSION (not a stick image)"
  have="$(head -1 "$IMAGE/VERSION")"
  [[ "$have" == "$VERSION" ]] || die "$IMAGE is version $have, not $VERSION"
  "$HERE/stick-sums.sh" --check "$IMAGE"
fi

# Earlier releases beside this one: ~/prepstick-updates/<version>/release.json, and
# <version>/files/downloads.json for the add-ons they published.
PREVIOUS=()
for r in "$(dirname "$OUT")"/*/release.json; do
  [[ -f "$r" && "$(dirname "$r")" != "$OUT" ]] || continue
  PREVIOUS+=(--previous "$r")
  [[ ! -f "$(dirname "$r")/files/downloads.json" ]] || PREVIOUS+=(--published "$(dirname "$r")/files")
done

log "== update files -> $OUT/files"
"$TOOL" build --image "$IMAGE" --out "$OUT/files" --version "$VERSION" \
  --signing-keys "$KEYS/signing.keys" --launcher-keys "$KEYS/launcher.keys" \
  --history "$ROOT/packaging/update/history.json" --gate "$ROOT/evals/gate.json" \
  ${PREVIOUS[@]+"${PREVIOUS[@]}"} ${TOOL_ARGS[@]+"${TOOL_ARGS[@]}"}
cp "$OUT/files/release.json" "$OUT/release.json"

log "== done"
log "   files:        $OUT/files (downloads.json and SHA256SUMS list them)"
log "   next:         apply PrepStick-$VERSION.prepstick-update to a fixture stick of every"
log "                 released version on Windows, macOS and Linux, run"
log "                 scripts/stick-sums.sh --check on each, start the app, then upload"
log "                 (docs/download-page.md)."
