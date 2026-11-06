# Quote marks around a whole title are removed at build time

- Date: 2026-11-05
- Status: accepted

## Decision

`prepstick_library::build::clean_title` removes literal quote marks (`"`, `'`, curly double or single) that wrap the whole title, any number of matching pairs, when the rest has no quote marks of that kind. `library-build build` applies it to every article title, and the ZIM converter applies it too. Quotes inside a title are kept (`'The All-Species Living Tree' Project`, `"A" and "B"`). `dev-stick/library` was rebuilt (31 s): `"Aquifex aeolicus"` and `"Tropheryma"` now browse under A and T.

## Why

WikiMed has a few articles whose Wikipedia titles include quote marks (their URLs are `%22...%22`). Kept as is, they sort and browse under "#" with the 1,700 titles that really start with a digit or symbol, where nobody looks for a bacterium.
