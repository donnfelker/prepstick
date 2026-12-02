# Library license allowlist and exclusion rules

- Date: 2026-11-05
- Status: accepted

## Decision

`library-build` refuses an article unless its license is `public-domain`, `CC0-1.0`, `CC-BY-<ver>`, or `CC-BY-SA-<ver>`. Any license with an NC term is refused with an explicit message, and ND licenses are refused by the allowlist. URLs are refused for the MedlinePlus A.D.A.M. encyclopedia (`medlineplus.gov/ency/`), MedlinePlus drug pages (`/druginfo/meds/`, which are ASHP monographs), `ashp.org`, wikiHow, iFixit, Appropedia, and anything naming "zimgit". MedlinePlus articles must carry a credit line naming MedlinePlus, and CC BY content must carry a credit line. Library ids may not start with `doc-`.

## Why

The plan's exclusion checks name these sources. An allowlist is safer than a blocklist for licenses: an unknown license fails the build instead of shipping. ND content cannot be split into passages without making an adaptation.
