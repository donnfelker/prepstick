#!/usr/bin/env bash
# Make the voice test clips from questions.json with macOS `say` (synthetic speech, no
# third-party recordings). Writes two files per question into audio/:
#   <id>.wav  16 kHz mono 16-bit PCM (what the browser sends after it converts a recording)
#   <id>.m4a  AAC in MP4 at the voice's own rate (22.05 kHz) (like a phone's voice recorder file; the server decodes it)
# macOS only (say, afconvert). Usage: evals/voice/make-audio.sh

set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUT="$HERE/audio"
mkdir -p "$OUT"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/prepstick-voice.XXXXXX")"

python3 - "$HERE/questions.json" > "$TMP/list.tsv" <<'PY'
import json, sys
for q in json.load(open(sys.argv[1]))["questions"]:
    print("\t".join([q["id"], q["voice"], str(q["rate"]), q["text"]]))
PY

while IFS=$'\t' read -r id voice rate text; do
  say -v "$voice" -r "$rate" -o "$TMP/$id.aiff" "$text"
  afconvert -f WAVE -d LEI16@16000 -c 1 "$TMP/$id.aiff" "$OUT/$id.wav"
  afconvert -f m4af -d aac -b 64000 "$TMP/$id.aiff" "$OUT/$id.m4a"
  echo "$id ($voice)"
done < "$TMP/list.tsv"

case "$TMP" in */prepstick-voice.*) find "$TMP" -type f -delete && rmdir "$TMP" ;; esac
