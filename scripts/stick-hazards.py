#!/usr/bin/env python3
"""Write a stick's danger list (library/hazards.json) for the answer self-check.

Usage: stick-hazards.py SRC LIBRARY_DIR

SRC is the full list (tools/library-build/data/hazards.json). Only entries whose quote
is in the passage they name, in one of LIBRARY_DIR/index/*.sqlite, are kept, so a pack
left off the stick takes its entries with it. Everything else in SRC is copied as is.
Used by make-stick.sh and make-dev-stick.sh.
"""

import json
import os
import sqlite3
import sys

src, lib = sys.argv[1], sys.argv[2]
with open(src, encoding="utf-8") as f:
    data = json.load(f)
idx = os.path.join(lib, "index")
names = sorted(n for n in os.listdir(idx) if n.endswith(".sqlite") and not n.startswith("."))
files = [n for n in names if n != "library.sqlite"] or [n for n in names if n == "library.sqlite"]
dbs = [sqlite3.connect("file:" + os.path.join(idx, n) + "?immutable=1", uri=True) for n in files]


def squash(s):
    return " ".join(s.split())


kept = []
for h in data["hazards"]:
    s = h["source"]
    row = None
    for db in dbs:
        row = db.execute(
            "SELECT text FROM passages WHERE article_id = ? AND idx = ?",
            (s["article_id"], s["passage"]),
        ).fetchone()
        if row:
            break
    if row and squash(s["quote"]) in squash(row[0]):
        kept.append(h)
    else:
        print(f"   danger list: {h['id']} left out, its source {s['article_id']}#{s['passage']} is not on this stick")
for db in dbs:
    db.close()
data["hazards"] = kept
tmp = os.path.join(lib, "hazards.json.tmp")
with open(tmp, "w", encoding="utf-8") as f:
    json.dump(data, f, indent=2, ensure_ascii=False)
    f.write("\n")
os.replace(tmp, os.path.join(lib, "hazards.json"))
print(f"   danger list: {len(kept)} entries")
