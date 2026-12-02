# CDC pages come from the CDC content syndication API

- Date: 2026-11-05
- Status: accepted

## Decision

`library-build fetch cdc` reads the catalog at `https://tools.cdc.gov/api/v2/resources/media?mediatype=html&language=english` (paged, `pagenum` starts at 1) and fetches each kept page's content from `/api/v2/resources/media/<id>/syndicate`. Articles keep the page's `sourceUrl` on www.cdc.gov. Only pages in an allowlist of topic folders (food and water illness, animal and insect borne disease, vaccine-preventable disease, respiratory illness, other infections, hygiene, emergencies; see `sources::CDC_FOLDERS`) are kept, and program pages (`/php/`), data and dashboard pages, surveillance reports, and MMWR are skipped.

## Why

www.cdc.gov answers 403 to scripted requests. The syndication API is CDC's official way to reuse its content and needs no key. It does not hold every CDC page: winter weather, extreme heat, and carbon monoxide pages were not in the catalog on 2026-11-05, so those topics come from Ready.gov, EPA, MedlinePlus, and the Army manuals instead.
