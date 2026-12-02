# Full Wikipedia pack: Kiwix top1m nopic ZIM, its own pack `wikipedia-full`

- Date: 2026-11-14
- Status: accepted (partly supersedes the "how to build" part of `2026-11-05-library-wikipedia-full-pack-deferred.md`, whose follow-ups this work does)

## Decision

The Full Wikipedia pack is built from the Kiwix ZIM **`wikipedia_en_top1m_nopic_2026-04.zim`**: English Wikipedia, the 1 million most read articles, full text, no pictures.

- File: 17,134,155,148 bytes (16.0 GiB), published 2026-05-02 on download.kiwix.org.
- SHA-256: `f0ad000be866fa576448a861e42cbaecd87df0d376c1f97f36e12aef58082662` (Kiwix's `.sha256` file; the download was checked against it).
- License: CC BY-SA 4.0 (Wikipedia contributors). `library-build fetch wikipedia` checks the ZIM metadata (English Wikipedia, CC BY-SA, no excluded source) before it converts anything.
- Pack id `wikipedia-full`, name "Full Wikipedia", article ids `wikipedia-<slug>`, category "Encyclopedia", weight 1.0 (below the official sources, as for WikiMed).
- Articles already in Essentials as WikiMed are skipped (`fetch --skip-urls-in <essentials pack>`, matched by en.wikipedia.org URL). WikiMed's ZIM is newer (2026-10) and those articles keep their medical categories; keeping both would put the same passage twice in a result list.
- It is a separate pack: Essentials stays as it is and works without it. `make-stick.sh` leaves it out unless `--include-pack wikipedia-full` is given.
- Licensing on the stick: each article keeps its credit line (`Wikipedia contributors, "<Title>", Wikipedia, The Free Encyclopedia, CC BY-SA 4.0 (via Kiwix wikipedia_en_top1m_nopic_2026-04.zim). Converted to plain text.`) and source URL in the index, shown with every citation. `LICENSES.md` has the CC BY-SA notice and points to `LICENSES-wikipedia-full.md`, which lists every article (see `2026-11-14-library-large-pack-build.md`). `licenses/Wikipedia-CC-BY-SA-4.0.txt` has a plain notice and the full license text.

## Why

The stick is 64 GB (about 59.6 GiB usable on exFAT). Models take about 8.5 GB, maps about 5 GB, Essentials about 1.6 GB. That leaves about 40 GB, and the Full pack should leave room for user documents and chats.

| Kiwix ZIM (English Wikipedia) | Size | Articles | Text | Verdict |
|---|---:|---|---|---|
| `wikipedia_en_all_maxi_2026-08` | 119 GB | all, about 6.9 M | full, pictures | does not fit |
| `wikipedia_en_all_nopic_2026-06` | 49 GB | all | full | text alone would be about 2 to 3 times top1m; index would not fit beside models and maps |
| `wikipedia_en_all_mini_2026-09` | 13 GB | all | lead section and infobox only | lost: most "how" and "why" content is past the lead |
| **`wikipedia_en_top1m_nopic_2026-04`** | **16 GB** | **top 1 M** | **full** | **chosen** |
| `wikipedia_en_top_nopic_2026-09` | 2.6 GB | a much smaller "top" selection | full | too small to be the "Full" pack |
| `*_maxi` variants | 6.5 to 46 GB | | pictures | pictures are dropped by the converter anyway |

The 1 million most read articles cover nearly everything a person looks up; the other 5.9 million are mostly short articles on places, species, people, and sports seasons. `top1m_nopic` is the newest top1m build (2026-04). Built sizes and the space table are in `docs/library-sources.md` ("Full Wikipedia pack").

Downloads: the default mirror ran at 1 MB/s, so the file was fetched in 32 ranged parts from the mirrors in Kiwix's `.meta4` list (wi.mirror.driftle.ss, dumps.wikimedia.org, ftpmirror.your.org, ny.mirror.driftle.ss, mirrors.dotsrc.org) and joined, then checked against the SHA-256. A plain `curl -C -` from download.kiwix.org gives the same file.
