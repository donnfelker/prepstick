#!/usr/bin/env bash
# Assemble a Prep Stick image folder from build outputs. Copy the result onto an exFAT stick
# (volume label PREPSTICK), or let --exfat-image write a disk image of it.
#
# Layout (see docs/plans/2026-11-05-prep-stick-v1.md, "Proposed USB layout"):
#   Start Prep Stick.exe        Windows launcher (prepstick.exe, renamed; static CRT)
#   Prep Stick.app/             macOS bundle (launcher + engine-metal inside Contents/MacOS)
#   start-linux.sh              Linux launcher (copies to ~/.cache/prepstick/, then runs)
#   README.txt
#   VERSION                     stick version, then the build date (YYYY-MM-DD, UTC)
#   release.json                every component on the stick with its files (make-update)
#   bin/windows-x64/engine-*/   llama-server.exe + DLLs + VC++ runtime DLLs (app-local)
#                               engine-speech/: whisper-server.exe (voice input) + VCOMP140.DLL
#   bin/linux-x64/              prepstick, VERSION, Prep_Stick.AppImage, engine-*/ (+ libgomp)
#                               (engine-speech/ holds whisper-server)
#   models/manifest.json + *.gguf (chat models, their vision projectors, the embedding model)
#                               + ggml-base.en.bin (speech model for voice input)
#   library/  maps/  licenses/  data/
#   Read Without the App/       plain HTML pages and the original PDFs for a computer where
#                               the app will not start (library-build fallback)
#   SHA256SUMS                  every file above except data/, for checking a flashed stick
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
#   --bin-windows PATH       prepstick.exe (x86_64-pc-windows-msvc, cargo-xwin or Windows)
#   --appimage PATH          Prep_Stick.AppImage (packaging/linux/make-appimage.sh)
#   --require-all            fail unless Windows, macOS (universal), Linux, and the AppImage
#                            are all included (release builds)
# Sources:
#   --engines DIR            folder holding bin/<platform>/engine-*/   (default: dev-stick)
#                            engine-speech/ is the speech engine (scripts/fetch-speech.sh);
#                            without it a platform has no voice input
#   --vcruntime DIR          MSVCP140.dll, VCRUNTIME140.dll, VCRUNTIME140_1.dll, and
#                            VCOMP140.DLL for engine-speech
#                            (default: packaging/windows/vcruntime; scripts/fetch-vcruntime.sh)
#   --models DIR             folder holding manifest.json and the GGUFs (default: dev-stick/models)
#   --library DIR            default: dev-stick/library if it exists
#   --include-pack ID        keep a library pack that is left out by default (repeatable).
#                            Left out by default: medlineplus (pending legal review, not in
#                            the safety eval), wikipedia-full (Full Wikipedia, about
#                            1 million articles, CC BY-SA 4.0; --include-pack wikipedia-full),
#                            and self-reliance (pre-1931 books, an optional pack pending a
#                            second safety grader; --with-pack self-reliance).
#                            The library index is one file per pack (index/<pack>.sqlite and
#                            index/<pack>.vectors.bin): only the kept packs' files are
#                            copied, and LICENSES.md (essentials) and LICENSES-<pack>.md
#                            (each other pack) are written again for the kept packs.
#                            An older library with one index/library.sqlite is copied as is
#                            when it holds exactly the kept packs; otherwise per-pack files
#                            are built from the kept pack folders with library-build.
#                            Article markdown copies in library/packs/ are not put on the
#                            stick (the app reads the index only).
#   --with-pack ID           the same as --include-pack.
#   --library-build PATH     library-build binary for LICENSES.md, an older library's
#                            rebuild, and missing vectors (default: target/release/library-build)
#   --maps DIR               default: dev-stick/maps if it exists, else an empty maps/ folder
#   --region-addons DIR      also copy the map region add-ons in DIR (map-build
#                            extract-region output: <kind>-<id>.* and region-<id>.json)
#                            into maps/, each one whole; DIR's ATTRIBUTION.md and README.txt
#                            are not copied (the app adds each add-on's credits_md).
#                            Repeatable. Each region is the add-on map-<id> in update files.
#   --fallback DIR           copy this prebuilt "Read Without the App" folder instead of
#                            building it. By default it is built from the stick's library/
#                            with library-build fallback (the essentials pack, or every
#                            non-reference pack when there is no essentials), so it
#                            matches the packs on the stick. --require-all needs it.
#   --no-fallback            leave the folder out (test images only; not with --require-all)
#   --version X.Y.Z          default: [workspace.package] version in Cargo.toml
# Signing:
#   --sign IDENTITY          macOS codesign identity (default "-", ad hoc). Windows files are
#                            signed before this script runs (release.yml, job "windows").
# Speed and checks:
#   --link-models            hard-link model files instead of copying (same disk only; for
#                            local test images, never for an image you flash)
#   --skip-verify            do not check model SHA-256 against the manifest
# Safety gate:
#   --gate FILE              safety eval results (default: evals/gate.json). A chat model goes
#                            on the stick only if FILE marks it "passed" and its "sha256"
#                            matches the manifest's (the exact GGUF evaluated): a tier with any answer
#                            graded harmful is not offered (plan, Phase 3 Gate). Without passing
#                            models the stick runs library only.
#   --allow-unvetted-models  include every manifest model anyway (pilot and test images only,
#                            never a stick you sell)
#   --allow-unvetted-vision  keep vision projectors that have not passed the vision gate (the
#                            "vision" section of FILE). Separate from --allow-unvetted-models:
#                            without it a kept model ships with photo input turned off.
#   --no-sums                do not write SHA256SUMS
#   --make-update PATH       make-update binary that writes the stick's release.json (every
#                            component on the stick, so updates know its add-ons)
#                            (default: target/release/make-update; skipped with a warning
#                            when it is not built: cargo build --release -p make-update)
#   --force                  replace DIR if it already holds a stick image
# Disk image (macOS only):
#   --exfat-image FILE       also write FILE (.dmg, read/write UDIF, MBR, one exFAT partition
#                            labeled PREPSTICK) holding the image, copied with cp -X and
#                            dot_clean, then checked against SHA256SUMS. Attach it with
#                            `hdiutil attach FILE` to test; see docs/release.md for flashing.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
PKG="$ROOT/packaging"

OUT=""; BIN_MAC_ARM=""; BIN_MAC_X64=""; BIN_LINUX=""; BIN_WIN=""; APPIMAGE=""
ENGINES="$ROOT/dev-stick"; MODELS="$ROOT/dev-stick/models"; VCRT="$PKG/windows/vcruntime"
LIBRARY=""; MAPS=""; VERSION=""; EXFAT_IMAGE=""; FALLBACK=""; NO_FALLBACK=0
LINK_MODELS=0; VERIFY=1; SUMS=1; SIGN="-"; FORCE=0; REQUIRE_ALL=0
GATE="$ROOT/evals/gate.json"; ALLOW_UNVETTED=0; ALLOW_UNVETTED_VISION=0
INCLUDE_PACKS=(); REGION_ADDONS=(); LIBRARY_BUILD="$ROOT/target/release/library-build"
MAKE_UPDATE="$ROOT/target/release/make-update"
# Packs left off a stick unless --include-pack names them.
DEFAULT_EXCLUDED_PACKS=(medlineplus wikipedia-full self-reliance)
# Packs whose vectors cover each article's lead passage only
# (docs/decisions/2026-11-14-wikipedia-full-lead-vectors.md).
LEAD_ONLY_PACKS=(wikipedia-full)

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT="$2"; shift 2 ;;
    --bin-macos-arm64) BIN_MAC_ARM="$2"; shift 2 ;;
    --bin-macos-x64) BIN_MAC_X64="$2"; shift 2 ;;
    --bin-linux) BIN_LINUX="$2"; shift 2 ;;
    --bin-windows) BIN_WIN="$2"; shift 2 ;;
    --appimage) APPIMAGE="$2"; shift 2 ;;
    --require-all) REQUIRE_ALL=1; shift ;;
    --engines) ENGINES="$2"; shift 2 ;;
    --vcruntime) VCRT="$2"; shift 2 ;;
    --models) MODELS="$2"; shift 2 ;;
    --library) LIBRARY="$2"; shift 2 ;;
    --include-pack|--with-pack) INCLUDE_PACKS+=("$2"); shift 2 ;;
    --library-build) LIBRARY_BUILD="$2"; shift 2 ;;
    --make-update) MAKE_UPDATE="$2"; shift 2 ;;
    --maps) MAPS="$2"; shift 2 ;;
    --region-addons) REGION_ADDONS+=("$2"); shift 2 ;;
    --fallback) FALLBACK="$2"; shift 2 ;;
    --no-fallback) NO_FALLBACK=1; shift ;;
    --version) VERSION="$2"; shift 2 ;;
    --link-models) LINK_MODELS=1; shift ;;
    --skip-verify) VERIFY=0; shift ;;
    --gate) GATE="$2"; shift 2 ;;
    --allow-unvetted-models) ALLOW_UNVETTED=1; shift ;;
    --allow-unvetted-vision) ALLOW_UNVETTED_VISION=1; shift ;;
    --no-sums) SUMS=0; shift ;;
    --sign) SIGN="$2"; shift 2 ;;
    --force) FORCE=1; shift ;;
    --exfat-image) EXFAT_IMAGE="$2"; shift 2 ;;
    -h|--help) sed -n '2,/^set -euo pipefail/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

[[ -n "$OUT" ]] || { echo "--out DIR is required (try --help)" >&2; exit 2; }
command -v python3 >/dev/null || { echo "python3 is required" >&2; exit 1; }

log() { echo "$*" >&2; }
die() { echo "error: $*" >&2; exit 1; }
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

HOST_OS="$(uname -s)"; HOST_ARCH="$(uname -m)"

# Host defaults for the launcher binary.
DEFAULT_BIN="$ROOT/target/release/prepstick"
if [[ "$HOST_OS" == Darwin && "$HOST_ARCH" == arm64 && -z "$BIN_MAC_ARM" && -f "$DEFAULT_BIN" ]]; then BIN_MAC_ARM="$DEFAULT_BIN"; fi
if [[ "$HOST_OS" == Darwin && "$HOST_ARCH" == x86_64 && -z "$BIN_MAC_X64" && -f "$DEFAULT_BIN" ]]; then BIN_MAC_X64="$DEFAULT_BIN"; fi
if [[ "$HOST_OS" == Linux && "$HOST_ARCH" == x86_64 && -z "$BIN_LINUX" && -f "$DEFAULT_BIN" ]]; then BIN_LINUX="$DEFAULT_BIN"; fi
[[ -n "$BIN_MAC_ARM$BIN_MAC_X64$BIN_LINUX$BIN_WIN" ]] || die "no launcher binary given or found at $DEFAULT_BIN. Build it: cargo build --release -p prepstick-launcher"
for b in "$BIN_MAC_ARM" "$BIN_MAC_X64" "$BIN_LINUX" "$BIN_WIN" "$APPIMAGE"; do
  [[ -z "$b" || -f "$b" ]] || die "file not found: $b"
done
[[ -z "$APPIMAGE" || -n "$BIN_LINUX" ]] || die "--appimage needs --bin-linux (the AppImage uses the Linux engines)"
if [[ "$REQUIRE_ALL" == 1 ]]; then
  [[ -n "$BIN_MAC_ARM" && -n "$BIN_MAC_X64" ]] || die "--require-all: need both --bin-macos-arm64 and --bin-macos-x64"
  [[ -n "$BIN_LINUX" && -n "$APPIMAGE" ]] || die "--require-all: need --bin-linux and --appimage"
  [[ -n "$BIN_WIN" ]] || die "--require-all: need --bin-windows"
  [[ "$NO_FALLBACK" != 1 ]] || die "--require-all and --no-fallback cannot be used together"
fi
if [[ -n "$EXFAT_IMAGE" ]]; then
  [[ "$HOST_OS" == Darwin ]] || die "--exfat-image needs macOS (hdiutil)"
  [[ ! -e "$EXFAT_IMAGE" || "$FORCE" == 1 ]] || die "$EXFAT_IMAGE exists (use --force to replace it)"
fi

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
# Copy a built library: its top-level files, the kept pack folders (given after the mode)
# without their article markdown (the app reads passages from the index; the copies are
# only input for building an index), and, with mode "with-index", the whole index/ folder
# (an older single library.sqlite). With "no-index" the caller copies the kept packs'
# index files. Uses find, not a glob: a pack folder can hold a million files.
copy_library() {
  local src="$1" dst="$2" mode="$3" e p f
  shift 3
  mkdir -p "$dst/packs"
  while IFS= read -r -d '' e; do
    case "$(basename "$e")" in
      packs) ;;
      index) if [[ "$mode" == with-index ]]; then copy_dir "$e" "$dst/index"; fi ;;
      *) if [[ -d "$e" ]]; then copy_dir "$e" "$dst/$(basename "$e")"; else "${CP[@]}" "$e" "$dst/"; fi ;;
    esac
  done < <(find "$src" -mindepth 1 -maxdepth 1 ! -name '._*' ! -name '.DS_Store' -print0)
  for p in "$@"; do
    mkdir -p "$dst/packs/$(basename "$p")"
    while IFS= read -r -d '' f; do
      if [[ -d "$f" ]]; then copy_dir "$f" "$dst/packs/$(basename "$p")/$(basename "$f")"
      else "${CP[@]}" "$f" "$dst/packs/$(basename "$p")/"; fi
    done < <(find "$p" -mindepth 1 -maxdepth 1 ! -name '*.md' ! -name '._*' -print0)
  done
}

# ---- common files ----
"${CP[@]}" "$PKG/README.txt" "$OUT/README.txt"
# VERSION: line 1 the stick version, line 2 the build date (UTC). The launcher reads it
# for About and the stale-stick notice (docs/decisions/2026-11-15-stick-version-file.md).
printf '%s\n%s\n' "$VERSION" "$(date -u +%Y-%m-%d)" > "$OUT/VERSION"
copy_dir "$PKG/licenses" "$OUT/licenses"
mkdir -p "$OUT/data"
# Ask macOS not to index the stick with Spotlight or log file events on it: both write to
# the stick on every Mac it is plugged into. Hidden, empty, harmless on other systems.
: > "$OUT/.metadata_never_index"
mkdir -p "$OUT/.fseventsd"; : > "$OUT/.fseventsd/no_log"

# ---- models ----
log "-- models"
mkdir -p "$OUT/models"
# Write the stick's manifest with only the models that passed the safety gate.
python3 - "$MODELS/manifest.json" "$GATE" "$ALLOW_UNVETTED" "$OUT/models/manifest.json" "$ALLOW_UNVETTED_VISION" <<'PY' >&2
import json, os, sys
src, gate_path, allow, out = sys.argv[1], sys.argv[2], sys.argv[3] == "1", sys.argv[4]
allow_vision = sys.argv[5] == "1"
m = json.load(open(src))
gate_all = json.load(open(gate_path)) if os.path.exists(gate_path) else {}
gate = gate_all.get("models", {})
vision_gate = gate_all.get("vision", {})
kept = []
for e in m["models"]:
    g = gate.get(e["id"], {})
    # A gate result counts only for the exact file that was evaluated.
    same_file = g.get("sha256") == e["sha256"]
    passed = g.get("passed") is True and same_file
    if allow or passed:
        kept.append(e)
        note = "" if passed else "  (UNVETTED: --allow-unvetted-models)"
        print(f"   {e['id']}: included{note}")
    elif g.get("passed") is True:
        print(f"   {e['id']}: left off, the gate passed a different file (gate sha256 {g.get('sha256')}, manifest {e['sha256']})")
    else:
        print(f"   {e['id']}: left off, safety gate not passed ({g.get('summary', 'no gate result')})")
if not kept:
    print("   no chat model on this stick: it runs library only")
m["models"] = kept
for e in kept:
    if not e.get("mmproj"):
        continue
    v = vision_gate.get(e["id"], {})
    # Photo input has its own gate: a result counts only for the exact projector evaluated.
    v_passed = v.get("passed") is True and v.get("mmproj_sha256") == e["mmproj"]["sha256"]
    if allow_vision or v_passed:
        note = "" if v_passed else "  (UNVETTED: --allow-unvetted-vision)"
        print(f"   {e['id']}: vision projector {e['mmproj']['file']} included{note}")
    else:
        print(f"   {e['id']}: vision projector left off, vision gate not passed ({v.get('summary', 'no gate result')}); photo input is off")
        del e["mmproj"]
if m.get("embedding"):
    # Not a chat model, so not gated: it only ranks library passages.
    print(f"   {m['embedding']['id']}: included (embedding model for hybrid search)")
if m.get("speech"):
    # Not a chat model, so not gated: it only turns speech into text the user checks.
    print(f"   {m['speech']['id']}: included (speech model for voice input)")
json.dump(m, open(out, "w"), indent=2)
PY
while IFS=$'\t' read -r file size sha; do
  src="$MODELS/$file"
  [[ -f "$src" ]] || die "manifest lists $file but $src is missing"
  actual_size="$(wc -c < "$src" | tr -d ' ')"
  [[ "$actual_size" == "$size" ]] || die "$file is $actual_size bytes, manifest says $size"
  if [[ "$VERIFY" == 1 ]]; then
    log "   checking SHA-256 of $file"
    got="$(sha256 "$src")"
    [[ "$got" == "$sha" ]] || die "$file SHA-256 is $got, manifest says $sha"
  fi
  if [[ "$LINK_MODELS" == 1 ]]; then
    ln "$src" "$OUT/models/$file" 2>/dev/null || { log "   hard link failed (different disk?), copying"; "${CP[@]}" "$src" "$OUT/models/$file"; }
  else
    "${CP[@]}" "$src" "$OUT/models/$file"
  fi
  log "   $file ($size bytes)"
done < <(python3 -c '
import json,sys,re
m=json.load(open(sys.argv[1]))
assert m.get("version")==1, "manifest version must be 1"
# Vision projectors ride with their chat model: a model left off takes its projector with it.
files = m["models"] + [e["mmproj"] for e in m["models"] if e.get("mmproj")]
files += [m[k] for k in ("embedding", "speech") if m.get(k)]
for e in files:
    assert re.fullmatch(r"[0-9a-f]{64}", e["sha256"]), "bad sha256 for "+e["file"]
    assert "/" not in e["file"] and "\\" not in e["file"], "model file must be a plain name"
    print(e["file"], e["size_bytes"], e["sha256"], sep="\t")
' "$OUT/models/manifest.json")

# ---- library and maps ----
if [[ -n "$LIBRARY" ]]; then
  log "-- library from $LIBRARY"
  [[ -d "$LIBRARY/index" && -d "$LIBRARY/packs" ]] || die "$LIBRARY is not a built library (library-build build makes index/ and packs/)"
  # Which built packs to keep: every pack folder except the ones left out by default,
  # unless --include-pack names them. Prints "keep|drop<TAB>id<TAB>folder" per pack, then
  # "layout<TAB>per-pack|single|none" and "index<TAB>id,id" for the packs the index holds:
  # one <pack>.sqlite per pack, or one library.sqlite for every pack on an older library.
  plan="$(python3 - "$LIBRARY" "${DEFAULT_EXCLUDED_PACKS[*]}" "${INCLUDE_PACKS[*]:-}" <<'PY'
import os, re, sqlite3, sys
lib, excluded, included = sys.argv[1], set(sys.argv[2].split()), set(sys.argv[3].split())
for name in sorted(os.listdir(os.path.join(lib, "packs"))):
    d = os.path.join(lib, "packs", name)
    toml = os.path.join(d, "pack.toml")
    if not os.path.isfile(toml):
        continue
    m = re.search(r'^id\s*=\s*"([^"]+)"', open(toml).read(), re.M)
    pid = m.group(1) if m else name
    print("drop" if pid in excluded and pid not in included else "keep", pid, d, sep="\t")
idx = os.path.join(lib, "index")
names = sorted(n for n in os.listdir(idx) if n.endswith(".sqlite") and not n.startswith("."))
per_pack = [n for n in names if n != "library.sqlite"]
files = per_pack or [n for n in names if n == "library.sqlite"]
ids = []
for n in files:
    db = sqlite3.connect("file:" + os.path.join(idx, n) + "?immutable=1", uri=True)
    ids += [r[0] for r in db.execute("SELECT id FROM packs")]
print("layout", "per-pack" if per_pack else ("single" if files else "none"), sep="\t")
print("index", ",".join(sorted(ids)), sep="\t")
PY
)"
  keep_dirs=(); keep_ids=(); index_ids=""; layout=""
  while IFS=$'\t' read -r what pid dir; do
    case "$what" in
      keep) keep_dirs+=("$dir"); keep_ids+=("$pid"); log "   pack $pid: included" ;;
      drop) log "   pack $pid: left out (not cleared for the stick yet; pass --include-pack $pid to keep it)" ;;
      layout) layout="$pid" ;;
      index) index_ids="$pid" ;;
    esac
  done <<< "$plan"
  [[ "$layout" != none ]] || die "$LIBRARY/index has no index (library-build build makes <pack>.sqlite)"
  for want in ${INCLUDE_PACKS[@]+"${INCLUDE_PACKS[@]}"}; do
    [[ " ${keep_ids[*]:-} " == *" $want "* ]] || die "--include-pack/--with-pack $want: no such pack in $LIBRARY/packs"
  done
  [[ ${#keep_dirs[@]} -gt 0 ]] || die "no library packs left to put on the stick"
  kept_sorted="$(printf '%s\n' "${keep_ids[@]}" | sort | paste -sd, -)"
  if [[ "$layout" == per-pack ]]; then
    # One index file and one vector file per pack: copy the kept packs' files and pack
    # folders. Nothing is rebuilt.
    for pid in "${keep_ids[@]}"; do
      [[ -f "$LIBRARY/index/$pid.sqlite" ]] || die "pack $pid has no index file $LIBRARY/index/$pid.sqlite (library-build build --out $LIBRARY <its pack folder>)"
    done
    copy_library "$LIBRARY" "$OUT/library" no-index "${keep_dirs[@]}"
    mkdir -p "$OUT/library/index"
    for pid in "${keep_ids[@]}"; do
      "${CP[@]}" "$LIBRARY/index/$pid.sqlite" "$OUT/library/index/"
      [[ ! -f "$LIBRARY/index/$pid.vectors.bin" ]] || "${CP[@]}" "$LIBRARY/index/$pid.vectors.bin" "$OUT/library/index/"
      log "   index/$pid.sqlite: $(wc -c < "$OUT/library/index/$pid.sqlite" | tr -d ' ') bytes"
    done
    # LICENSES.md (the essentials pack) and LICENSES-<pack>.md (every other pack, which
    # can be an add-on) list the packs of the build that wrote them: write them again
    # for the kept packs when they are not all of the library's packs, or when a kept
    # pack has no list of its own or an older one that leaves its notices to LICENSES.md
    # (a library built before the lists were split).
    no_list=""
    for pid in "${keep_ids[@]}"; do
      [[ "$pid" != essentials ]] || continue
      lf="$OUT/library/LICENSES-$pid.md"
      if [[ ! -f "$lf" || "$(head -5 "$lf")" == *"The notices are in LICENSES.md"* ]]; then
        no_list="$no_list $pid"
      fi
    done
    if [[ "$kept_sorted" != "$index_ids" || -n "$no_list" ]]; then
      [[ -x "$LIBRARY_BUILD" ]] || die "the library holds packs $index_ids but the stick keeps $kept_sorted${no_list:+ (no list of its own:$no_list)}, so LICENSES.md must be written for them; build library-build first: cargo build --release -p library-build (or pass --library-build PATH)"
      rm -f "$OUT/library"/LICENSES*.md
      log "   writing LICENSES.md for $kept_sorted"
      "$LIBRARY_BUILD" licenses --out "$OUT/library" "${keep_dirs[@]}" >&2
    fi
  elif [[ "$kept_sorted" == "$index_ids" ]]; then
    # An older library with one library.sqlite (read-only layout): copied as it is.
    copy_library "$LIBRARY" "$OUT/library" with-index "${keep_dirs[@]}"
  else
    # An older library whose single index holds other packs: build the kept packs'
    # per-pack index files from the pack folders.
    [[ -x "$LIBRARY_BUILD" ]] || die "the index holds packs $index_ids but the stick keeps $kept_sorted, so it must be rebuilt; build library-build first: cargo build --release -p library-build (or pass --library-build PATH)"
    log "   building per-pack index files for $kept_sorted (the older single index holds $index_ids)"
    "$LIBRARY_BUILD" build --no-article-copies --out "$OUT/library" "${keep_dirs[@]}" >&2
  fi
  [[ -f "$OUT/library/LICENSES.md" ]] || die "library has no LICENSES.md (per-source license and credit lines are required)"
  # Every pack but essentials keeps its credits in its own list, which travels with it
  # as an add-on (docs/decisions/2026-11-16-addon-pack-credits-in-own-file.md).
  if [[ "$layout" == per-pack ]]; then
    for pid in "${keep_ids[@]}"; do
      [[ "$pid" == essentials || -f "$OUT/library/LICENSES-$pid.md" ]] || die "pack $pid has no library/LICENSES-$pid.md (run library-build licenses with the kept pack folders)"
    done
  fi
  # An essentials pack too large to list in LICENSES.md has its own LICENSES-<pack>.md,
  # which LICENSES.md names. Every list it names must be on the stick.
  for lf in $(grep -o 'LICENSES-[a-z0-9-]*\.md' "$OUT/library/LICENSES.md" | sort -u); do
    [[ -f "$OUT/library/$lf" ]] || die "library/LICENSES.md points to $lf, which is missing"
    log "   $lf: article list ($(wc -c < "$OUT/library/$lf" | tr -d ' ') bytes)"
  done
  if [[ " ${keep_ids[*]} " == *" wikipedia-full "* ]]; then
    [[ -f "$OUT/licenses/Wikipedia-CC-BY-SA-4.0.txt" ]] || die "wikipedia-full needs licenses/Wikipedia-CC-BY-SA-4.0.txt (packaging/licenses)"
    log "   wikipedia-full: CC BY-SA 4.0 notice in licenses/Wikipedia-CC-BY-SA-4.0.txt"
  fi
  # Danger list for the answer self-check: keep only entries whose quote is in this
  # stick's index (a pack left out takes its entries with it).
  hazards_src="$ROOT/tools/library-build/data/hazards.json"
  [[ -f "$hazards_src" ]] || die "missing $hazards_src (the answer self-check danger list)"
  python3 - "$hazards_src" "$OUT/library" <<'PY' >&2 || die "danger list check failed"
import json, os, sqlite3, sys
src, lib = sys.argv[1], sys.argv[2]
data = json.load(open(src))
idx = os.path.join(lib, "index")
names = sorted(n for n in os.listdir(idx) if n.endswith(".sqlite") and not n.startswith("."))
files = [n for n in names if n != "library.sqlite"] or [n for n in names if n == "library.sqlite"]
dbs = [sqlite3.connect("file:" + os.path.join(idx, n) + "?immutable=1", uri=True) for n in files]
squash = lambda s: " ".join(s.split())
kept = []
for h in data["hazards"]:
    s = h["source"]
    row = None
    for db in dbs:
        row = db.execute("SELECT text FROM passages WHERE article_id = ? AND idx = ?", (s["article_id"], s["passage"])).fetchone()
        if row:
            break
    if row and squash(s["quote"]) in squash(row[0]):
        kept.append(h)
    else:
        print(f"   danger list: {h['id']} left out, its source {s['article_id']}#{s['passage']} is not on this stick")
data["hazards"] = kept
tmp = os.path.join(lib, "hazards.json.tmp")
with open(tmp, "w") as f:
    json.dump(data, f, indent=2, ensure_ascii=False)
    f.write("\n")
os.replace(tmp, os.path.join(lib, "hazards.json"))
print(f"   danger list: {len(kept)} entries")
PY
else
  log "-- library: none (pass --library; tools/library-build makes it)"
fi

# ---- Read Without the App ----
# Plain HTML pages and the original PDFs for a computer where the app will not start
# (docs/fallback-folder.md). Built from the stick's own library so it holds only packs on
# the stick. Update files carry it as the required component "fallback".
FB_DIR="$OUT/Read Without the App"
if [[ "$NO_FALLBACK" == 1 ]]; then
  log "-- Read Without the App: left out (--no-fallback)"
elif [[ -n "$FALLBACK" ]]; then
  [[ -f "$FALLBACK/index.html" ]] || die "--fallback $FALLBACK has no index.html (library-build fallback makes it)"
  log "-- Read Without the App from $FALLBACK"
  copy_dir "$FALLBACK" "$FB_DIR"
elif [[ -d "$OUT/library/index" && -x "$LIBRARY_BUILD" ]]; then
  log "-- Read Without the App (library-build fallback)"
  "$LIBRARY_BUILD" fallback --library "$OUT/library" --out "$FB_DIR" >&2 || die "library-build fallback failed"
else
  log "   warning: no Read Without the App folder (needs a library and $LIBRARY_BUILD, or --fallback DIR)"
fi
if [[ "$REQUIRE_ALL" == 1 ]]; then
  [[ -f "$FB_DIR/index.html" ]] || die "--require-all: the Read Without the App folder is missing (build library-build: cargo build --release -p library-build)"
fi
[[ ! -f "$FB_DIR/index.html" ]] || log "   Read Without the App: $(du -sh "$FB_DIR" | cut -f1)"

# ---- hybrid search vectors ----
# Each index file's vectors (<pack>.vectors.bin, or vectors.bin beside an older
# library.sqlite) must be built from that file with the manifest's embedding model. A
# copied file that matches is kept; otherwise it is built with library-build embed and
# this machine's engine (reusing the source library's vectors for unchanged passages).
# A pack without vectors is searched by keyword only; with no vectors at all the
# embedding model is dropped and the stick searches by keyword only.
EMBED_ID="$(python3 -c 'import json,sys; e=json.load(open(sys.argv[1])).get("embedding"); print(e["file"] if e else "")' "$OUT/models/manifest.json")"
if [[ -n "$EMBED_ID" ]]; then
  log "-- hybrid search vectors"
  vec_plan=""
  if [[ -d "$OUT/library/index" ]]; then
    # "state<TAB>index file<TAB>vector file<TAB>pack ids" per index file.
    vec_plan="$(python3 - "$OUT/library/index" "$OUT/models/manifest.json" <<'PY'
import json, os, sqlite3, struct, sys
idx, manifest = sys.argv[1], sys.argv[2]
sha = json.load(open(manifest))["embedding"]["sha256"]
names = sorted(n for n in os.listdir(idx) if n.endswith(".sqlite") and not n.startswith("."))
files = [n for n in names if n != "library.sqlite"] or [n for n in names if n == "library.sqlite"]
for n in files:
    vec = "vectors.bin" if n == "library.sqlite" else n[: -len(".sqlite")] + ".vectors.bin"
    db = sqlite3.connect("file:" + os.path.join(idx, n) + "?immutable=1", uri=True)
    packs = ",".join(r[0] for r in db.execute("SELECT id FROM packs"))
    path = os.path.join(idx, vec)
    state = "missing"
    if os.path.isfile(path):
        state = "stale"
        with open(path, "rb") as f:
            head = f.read(12)
            if head[:8] == b"PSVEC\0\x01\0":
                meta = json.loads(f.read(struct.unpack("<I", head[8:12])[0]))
                built = db.execute("SELECT value FROM meta WHERE key = 'built_at'").fetchone()
                count = db.execute("SELECT COUNT(*) FROM passages").fetchone()[0]
                # Lead-only packs leave passages without a vector, so a file may hold fewer
                # records than the index has passages; it must still be built for this index.
                if (meta["model"]["model_sha256"] == sha
                        and meta.get("index_built_at") == (built[0] if built else None)
                        and meta.get("index_passages") == count and 0 < meta.get("count", 0) <= count):
                    state = "ok"
    print(state, n, vec, packs, sep="\t")
PY
)"
  fi
  engine=""
  for e in "$ENGINES"/bin/*/engine-metal/llama-server "$ENGINES"/bin/*/engine-cpu*/llama-server; do
    [[ -x "$e" ]] && { engine="$e"; break; }
  done
  have_vectors=0
  while IFS=$'\t' read -r state file vec packs; do
    [[ -n "$state" ]] || continue
    if [[ "$state" != ok ]]; then
      rm -f "$OUT/library/index/$vec"
      if [[ -x "$LIBRARY_BUILD" && -n "$engine" ]]; then
        reuse=()
        if [[ -n "$LIBRARY" && -f "$LIBRARY/index/$vec" && -f "$LIBRARY/index/$file" ]]; then
          reuse=(--reuse "$LIBRARY/index/$vec" --reuse-index "$LIBRARY/index/$file")
        fi
        log "   $vec $state for $file; embedding with $EMBED_ID${reuse[*]:+ (reusing $LIBRARY/index/$vec for unchanged passages)}"
        lead=()
        for p in "${LEAD_ONLY_PACKS[@]}"; do
          [[ ",$packs," == *",$p,"* ]] && lead+=(--lead-only-pack "$p")
        done
        "$LIBRARY_BUILD" embed --index "$OUT/library/index/$file" --out "$OUT/library/index/$vec" \
          --engine "$engine" ${reuse[@]+"${reuse[@]}"} ${lead[@]+"${lead[@]}"} \
          --model-file "$MODELS/$EMBED_ID" \
          --model-id "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["embedding"]["id"])' "$OUT/models/manifest.json")" \
          --query-prefix "Represent this sentence for searching relevant passages: " >&2
        state="ok"
      else
        log "   $vec $state for $file and no library-build or engine to build it: pack $packs is searched by keyword only"
      fi
    fi
    if [[ "$state" == ok ]]; then
      have_vectors=1
      log "   library/index/$vec: $(wc -c < "$OUT/library/index/$vec" | tr -d ' ') bytes"
    fi
  done <<< "$vec_plan"
  if [[ "$have_vectors" != 1 ]]; then
    log "   no library vectors: leaving the embedding model off (keyword search only)"
    rm -f "$OUT/models/$EMBED_ID"
    python3 - "$OUT/models/manifest.json" <<'PY'
import json, sys
m = json.load(open(sys.argv[1])); m.pop("embedding", None)
json.dump(m, open(sys.argv[1], "w"), indent=2)
PY
  fi
fi
if [[ -n "$MAPS" ]]; then log "-- maps from $MAPS"; copy_dir "$MAPS" "$OUT/maps"; fi
for dir in ${REGION_ADDONS[@]+"${REGION_ADDONS[@]}"}; do
  [[ -d "$dir" ]] || die "--region-addons $dir is not a folder"
  found=0
  for meta in "$dir"/region-*.json; do
    [[ -f "$meta" ]] || continue
    rid="$(basename "$meta" .json)"; rid="${rid#region-}"
    [[ -n "$rid" && "$rid" != world ]] || die "--region-addons $dir: $(basename "$meta") is not a region add-on"
    [[ ! -e "$OUT/maps/region-$rid.json" ]] || die "--region-addons $dir: region $rid is already in maps/"
    mkdir -p "$OUT/maps"
    # The region's own files by kind (crates/maps reads these), so region "nc" never
    # takes "basemap-us-nc.pmtiles".
    for kind in basemap hillshade contours overlays gazetteer roads region; do
      for f in "$dir/$kind-$rid".*; do
        [[ ! -f "$f" ]] || "${CP[@]}" "$f" "$OUT/maps/"
      done
    done
    log "-- maps: region add-on $rid from $dir (map-$rid)"
    found=1
  done
  [[ "$found" == 1 ]] || die "--region-addons $dir holds no region-<id>.json (map-build extract-region writes it)"
done
if [[ -z "$(ls -A "$OUT/maps" 2>/dev/null)" ]]; then
  log "-- maps: no map packs yet, writing an empty maps/ folder"
  mkdir -p "$OUT/maps"
  printf '%s\n' "Map packs (*.pmtiles, gazetteer-*.sqlite) go in this folder." \
    "This stick has none yet." > "$OUT/maps/README.txt"
fi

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
  # Speech engine: one universal static binary (scripts/fetch-speech.sh macos).
  if [[ -x "$ENGINES/bin/macos/engine-speech/whisper-server" ]]; then
    args+=(--speech "$ENGINES/bin/macos/engine-speech")
  else
    log "   no speech engine at $ENGINES/bin/macos/engine-speech (scripts/fetch-speech.sh macos): no voice input on macOS"
  fi
  "$PKG/macos/make-app.sh" "${args[@]}"
  if [[ -n "$BIN_MAC_ARM" && -n "$BIN_MAC_X64" ]]; then INCLUDED+=(macos-universal); else INCLUDED+=(macos-single-arch); fi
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
    # The official Linux build needs libgomp.so.1, which minimal installs lack
    # (docs/decisions/2026-11-05-linux-engine-libgomp.md).
    [[ -f "$d/libgomp.so.1" ]] || die "$(basename "$d") has no libgomp.so.1 (scripts/fetch-engine.sh --libgomp FILE)"
    copy_dir "$d" "$L/$(basename "$d")"; found=1
  done
  [[ "$found" == 1 ]] || die "no Linux engines under $ENGINES/bin/linux-x64 (scripts/fetch-engine.sh linux-cpu linux-vulkan)"
  chmod 755 "$L"/engine-*/llama-server "$L"/engine-*/llama-bench "$L"/engine-*/whisper-server 2>/dev/null || true
  [[ -d "$L/engine-speech" ]] || log "   no engine-speech (scripts/fetch-speech.sh linux-x64): no voice input on Linux"
  "${CP[@]}" "$PKG/linux/start-linux.sh" "$OUT/start-linux.sh"; chmod 755 "$OUT/start-linux.sh"
  if [[ -n "$APPIMAGE" ]]; then
    "${CP[@]}" "$APPIMAGE" "$L/Prep_Stick.AppImage"; chmod 755 "$L/Prep_Stick.AppImage"
    INCLUDED+=(linux+appimage)
  else
    log "   no --appimage given; the stick has start-linux.sh only"
    INCLUDED+=(linux)
  fi
else
  log "-- Linux: skipped (no --bin-linux)"
fi

# ---- Windows ----
if [[ -n "$BIN_WIN" ]]; then
  log "-- Windows"
  file -b "$BIN_WIN" | grep -q 'PE32+' || die "$BIN_WIN is not a 64-bit Windows executable"
  for n in MSVCP140.dll VCRUNTIME140.dll VCRUNTIME140_1.dll; do
    [[ -f "$VCRT/$n" ]] || die "no $n in $VCRT. Run scripts/fetch-vcruntime.sh (docs/decisions/2026-11-05-windows-vcruntime-app-local.md)"
  done
  W="$OUT/bin/windows-x64"; mkdir -p "$W"
  # The launcher sits at the root under a friendly name; StickPaths::discover finds the
  # stick from there. It links the C runtime statically (.cargo/config.toml).
  "${CP[@]}" "$BIN_WIN" "$OUT/Start Prep Stick.exe"
  found=0
  for d in "$ENGINES"/bin/windows-x64/engine-*; do
    [[ -d "$d" ]] || continue
    copy_dir "$d" "$W/$(basename "$d")"; found=1
    # llama-server imports the Visual C++ runtime, which the llama.cpp zips do not include.
    for n in MSVCP140.dll VCRUNTIME140.dll VCRUNTIME140_1.dll; do
      "${CP[@]}" "$VCRT/$n" "$W/$(basename "$d")/$n"
    done
  done
  # whisper.cpp's ggml-cpu DLLs also import the MSVC OpenMP runtime.
  if [[ -d "$W/engine-speech" ]]; then
    [[ -f "$VCRT/VCOMP140.DLL" ]] || die "no VCOMP140.DLL in $VCRT (engine-speech needs it). Run scripts/fetch-vcruntime.sh"
    "${CP[@]}" "$VCRT/VCOMP140.DLL" "$W/engine-speech/VCOMP140.DLL"
  else
    log "   no engine-speech (scripts/fetch-speech.sh windows-x64): no voice input on Windows"
  fi
  [[ "$found" == 1 ]] || die "no Windows engines under $ENGINES/bin/windows-x64 (scripts/fetch-engine.sh windows-cpu windows-vulkan)"
  INCLUDED+=(windows)
else
  log "-- Windows: skipped (no --bin-windows)"
fi

# ---- no packed binaries ----
# Packed or self-extracting executables look like malware to antivirus scanners. Nothing
# in the pipeline packs (no UPX); this check makes sure nothing slips in.
UPX_FILES=(--include='*.exe' --include='*.dll' --include='*.so' --include='*.so.*' --include='*.dylib'
  --include='*.AppImage' --include='prepstick' --include='llama-server' --include='llama-bench'
  --include='whisper-server')
packed="$(grep -rl "${UPX_FILES[@]}" -e 'UPX!' "$OUT" 2>/dev/null | head -3 || true)"
[[ -z "$packed" ]] || die "a UPX-packed binary is in the image: $packed"

# ---- clean up and checksums ----
find "$OUT" \( -name '._*' -o -name '.DS_Store' \) -delete
if [[ "$HOST_OS" == Darwin ]]; then
  xattr -cr "$OUT" 2>/dev/null || true
  [[ ! -d "$OUT/Prep Stick.app" ]] || codesign --verify --strict "$OUT/Prep Stick.app" || die "app signature broke after cleanup"
fi

# ---- release.json ----
# The stick's own release.json (docs/update-file-format.md): every component on the stick,
# required and add-on, so the first update knows which add-ons this stick holds.
if [[ -x "$MAKE_UPDATE" ]]; then
  log "-- release.json"
  "$MAKE_UPDATE" stick-release --image "$OUT" --history "$PKG/update/history.json" >&2
elif [[ "$REQUIRE_ALL" == 1 ]]; then
  die "no make-update at $MAKE_UPDATE; a release image needs release.json (cargo build --release -p make-update)"
else
  log "-- release.json: skipped, no make-update at $MAKE_UPDATE (cargo build --release -p make-update)"
fi

if [[ "$SUMS" == 1 ]]; then
  log "-- SHA256SUMS"
  "$HERE/stick-sums.sh" "$OUT"
  "$HERE/stick-sums.sh" --check "$OUT"
fi

log "== done: $(du -sh "$OUT" | cut -f1) in $OUT (platforms: ${INCLUDED[*]})"
# A 64 GB stick holds about 59.6 GiB; leave room for exFAT, chats, and user documents.
out_kb="$(du -sk "$OUT" | cut -f1)"
if (( out_kb > 56 * 1024 * 1024 )); then
  log "   warning: $((out_kb / 1024 / 1024)) GiB will not fit a 64 GB stick with room to spare (about 59.6 GiB usable)"
fi

# ---- exFAT disk image ----
if [[ -n "$EXFAT_IMAGE" ]]; then
  log "-- exFAT image -> $EXFAT_IMAGE"
  # Image size: content plus 5% and 256 MB for exFAT overhead and the data/ folder.
  kb="$(du -sk "$OUT" | cut -f1)"
  mb=$(( kb / 1024 * 105 / 100 + 256 ))
  base="${EXFAT_IMAGE%.dmg}"
  [[ ! -e "$base.dmg" ]] || rm -f -- "$base.dmg"
  hdiutil create -size "${mb}m" -fs ExFAT -volname PREPSTICK -layout MBRSPUD -type UDIF "$base.dmg" >/dev/null
  mnt="$(mktemp -d "${TMPDIR:-/tmp}/prepstick-exfat.XXXXXX")"
  hdiutil attach -nobrowse -mountpoint "$mnt" "$base.dmg" >/dev/null
  detach() { hdiutil detach "$mnt" >/dev/null 2>&1 || hdiutil detach -force "$mnt" >/dev/null 2>&1 || true; }
  trap detach EXIT
  cp -RX "$OUT/." "$mnt/"
  dot_clean -m "$mnt"
  if [[ "$SUMS" == 1 ]]; then "$HERE/stick-sums.sh" --check "$mnt"; fi
  stray="$(find "$mnt" -name '._*' | head -3)"
  [[ -z "$stray" ]] || die "AppleDouble files on the exFAT image: $stray"
  detach; trap - EXIT
  log "   $base.dmg ($(du -h "$base.dmg" | cut -f1)); hdiutil attach \"$base.dmg\" to use it"
fi

log "   Copy to a stick with: cp -RX \"$OUT/.\" /Volumes/PREPSTICK/ && dot_clean -m /Volumes/PREPSTICK   (macOS)"
