# Place order near a point

- Date: 2026-11-16
- Status: accepted

## Decision

When a place search has a point to measure from (`find_place` with `near` or "I'm here", `get_directions`, `/api/maps/places` with `lat` and `lon`), matches from the detailed regions stay nearest first, as before the world overview. Only matches from the world overview are ordered by how well the name matches (exact name, then names that start with the query, then the rest), each nearest first.

## Why

From Lyon, "paris" listed Seyssinet-Pariset and the Paris arrondissements before Paris itself. The fix first applied name order to every group. That broke kind searches in the detailed regions: map-build names an unnamed POI after its kind ("Gas station", "Hospital", "Police station"), so every unnamed one matched "gas station" exactly and came before a nearer named one such as "Ingles Gas Express". `get_directions` only routes to the first three matches, so the nearest one could drop out. The name problem only shows in the world list, which holds towns and no POIs, so the name order applies there alone.
