"""Stream the articles of a Kiwix ZIM file as JSON lines (build time only).

Used by `library-build fetch wikimed|wikipedia`, which runs it with the python in a
throwaway venv under tools/library-build/out/venv (`pip install libzim`). Nothing
here ships on the stick.

Each output line: {"path", "title", "categories": [...], "html"} where "html" is
only the article content (the `mw-content-text` div), not the page chrome.

With --metadata it prints one JSON object of the ZIM's metadata (Title, Creator,
Publisher, Source, Name, Language, License, ...) instead, so library-build can refuse
excluded sources before converting anything.

With <shard> <shards> it reads only that part of the ZIM's entries (contiguous id
ranges, so each process decompresses its own clusters), so several processes can
read one large ZIM in parallel.

usage: zim_dump.py <file.zim> [limit [shard shards]]
       zim_dump.py --metadata <file.zim>
"""

import json
import re
import sys

from libzim.reader import Archive

SKIP_PREFIXES = (
    "Wikipedia:", "Portal:", "Help:", "Template:", "Category:", "File:",
    "Special:", "Talk:", "User:", "Module:", "MediaWiki:", "Draft:",
)
CATS = re.compile(r'"wgCategories":(\[[^\]]*\])')
IS_ARTICLE = re.compile(r'"wgIsArticle":(true|false)')


def content_div(html):
    start = html.find('<div id="mw-content-text"')
    if start < 0:
        start = html.find("<body")
    if start < 0:
        return html
    end = html.find("</main>", start)
    if end < 0:
        end = html.find("</body>", start)
    return html[start:end] if end > 0 else html[start:]


def metadata(path):
    zim = Archive(path)
    out = {}
    for key in zim.metadata_keys:
        if key.startswith("Illustration") or key == "Counter":
            continue
        out[key] = bytes(zim.get_metadata(key)).decode("utf-8", "replace")
    json.dump(out, sys.stdout)
    sys.stdout.write("\n")


def main():
    if sys.argv[1] == "--metadata":
        metadata(sys.argv[2])
        return
    zim = Archive(sys.argv[1])
    limit = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    shard, shards = (int(sys.argv[3]), int(sys.argv[4])) if len(sys.argv) > 4 else (0, 1)
    lo = zim.entry_count * shard // shards
    hi = zim.entry_count * (shard + 1) // shards
    main_path = zim.main_entry.get_item().path if zim.has_main_entry else None
    out = sys.stdout
    n = 0
    for i in range(lo, hi):
        entry = zim.get_entry_by_id(i)
        if entry.is_redirect:
            continue
        path = entry.path
        if path == main_path or path.startswith(SKIP_PREFIXES) or path.startswith(("-/", "_")):
            continue
        item = entry.get_item()
        if not item.mimetype.startswith("text/html"):
            continue
        html = bytes(item.content).decode("utf-8", "replace")
        head = html[:20000]
        m = IS_ARTICLE.search(head)
        if m and m.group(1) == "false":
            continue
        cats = []
        m = CATS.search(head)
        if m:
            try:
                cats = json.loads(m.group(1))
            except ValueError:
                cats = []
        out.write(json.dumps({
            "path": path,
            "title": entry.title,
            "categories": cats,
            "html": content_div(html),
        }))
        out.write("\n")
        n += 1
        if limit and n >= limit:
            break
    out.flush()


if __name__ == "__main__":
    main()
