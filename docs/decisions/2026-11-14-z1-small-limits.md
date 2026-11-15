# Spot outside the map, pharmacy filter, transcribe decode limits

- Date: 2026-11-14
- Status: accepted

## Decision

- **Spot outside the map.** `GET /api/maps/spot` for a point more than 0.1 degrees (about 10 km) outside every region's bounds returns `outside_region: true` with no `nearby` or `nearest` places, and "Ask about this spot" says "this spot is outside the offline map on this stick, so no places are listed for it". Before, a tap in New York with the Buncombe County map listed Asheville places 900 km away as "nearest". Points inside the margin are listed as before.
- **Pharmacy filter.** `map-build` reads the OSM `shop` tag, and a feature tagged `amenity=pharmacy` or `healthcare=pharmacy` is not a pharmacy when its `shop` is tobacco, e-cigarette, vape, cannabis, hemp, cbd, headshop, or alcohol, or its name has tobacco, vape, vapor, smoke shop, CBD, hemp, kratom, hookah, cannabis, or dispensary. The Buncombe gazetteer listed "Pro-Max Tobacco and Vape" as a pharmacy (its OSM feature carries a pharmacy tag; the profile did not read `shop`). The dev-stick gazetteer keeps the old entry until the maps are rebuilt (`docs/needs-donn.md`).
- **Transcribe decode limits.** A sample rate over 192 kHz is refused (`415`), decoding stops at 23,136,000 mono samples (120.5 s at 192 kHz, about 92 MB of f32) whatever the header claims, and recordings are decoded one at a time across all requests (`transcribe::DECODE_SLOT`), as photos are (`2026-11-14-photo-decode-limits.md`).

## Why

Each closes a verifier finding from Z1. The spot margin matches the 0.02 to 0.1 degree margins pins and routes already allow at a region's edge. The name list is a fallback for features with no `shop` tag; a real pharmacy name rarely contains those words, and "Nearest pharmacy" sending someone to a vape shop for medicine is the worse error.
