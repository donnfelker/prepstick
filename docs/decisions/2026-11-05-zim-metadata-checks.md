# ZIM imports check the file's metadata, not only its name

- Date: 2026-11-05
- Status: accepted

## Decision

Before converting a ZIM, `library-build fetch wikimed|wikipedia` reads its metadata (`zim_dump.py --metadata`: Title, Creator, Publisher, Source, Name, Description, Tags, Language, License) and refuses it when:

- any of those source fields names wikiHow, iFixit, Appropedia, or zimgit;
- `License` is present and non-commercial, or present and not CC BY-SA;
- the content is not English Wikipedia: `Source` must be `en.wikipedia.org` (or, with no `Source`, `Creator` must say Wikipedia), and `Language` must be `eng` or `en` if given.

The file name check for "zimgit" stays as a first, cheap check.

## Why

The old check looked only at the file name, so a renamed wikiHow or zimgit ZIM would have been imported, and every article would have been stamped with an `en.wikipedia.org` URL and a Wikipedia CC BY-SA credit whatever the content was. Kiwix Wikipedia ZIMs (WikiMed 2026-10, Wikipedia 100 2026-08) carry `Creator: Wikipedia`, `Publisher: openZIM`, `Source: en.wikipedia.org`, `Language: eng`, and no `License` key, so they pass. Tests use metadata copied from the real WikiMed file and a fake wikiHow fixture (`fixtures/library/samples/zim-metadata-*.json`).
