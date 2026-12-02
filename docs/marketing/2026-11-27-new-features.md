# New features for the marketing site (2026-11-27)

Built and merged on `build/v1-foundation`. Each item says what the site may claim and what it must not. Rules that cover all copy: no medical, legal, or survival claims; answers can be wrong and are not professional advice; nothing ships with a price yet.

Live app for screenshots: the URL in the herdr message (port 4747, local only).

## 1. World map on every stick

- A world overview map is on every stick, with place search over 237,105 cities and towns worldwide (every place with 500 or more people, from GeoNames). Try "Paris": it finds Paris, France and Paris, Texas.
- It is an overview: countries, regions, cities and main roads, zoomed to about region level (zoom 8). Street-level detail and turn-by-turn directions come from a regional map (below).
- Claim: "A map of the whole world, offline, with search for any town." Don't claim street maps of the whole world on the stick.

## 2. Street maps for your region (add-ons)

- Street-level maps (zoom 15) for 15 world regions (North America, South America, UK and Ireland, Western Europe, Southern Europe, Central and Eastern Europe, Nordic and Baltic, Africa, Middle East, Russia and Central Asia, South Asia, East Asia, Southeast Asia, Australia, New Zealand) and all 50 US states.
- Each add-on has place search and safety places (hospitals, shelters, fire and police stations, pharmacies) from OpenStreetMap where available. US state add-ons and New Zealand also have offline turn-by-turn directions by car and on foot; the other world regions are too large for a road graph, so they have maps and place search only.
- They are downloads you add to the stick, not all on the stick at once: together they are about 200 GB; one state is small, North America is about 36 GB.
- Directions have no live traffic or closures, and the app says so on every route. Don't claim "real-time" anything.

## 3. Offline updates

- New versions and add-ons come as one downloaded update file. Leave it in the computer's Downloads folder or copy it to the stick, start Prep Stick, and it shows an Update screen: what changes, how much space it needs, then it applies it.
- Before it changes anything it backs up your chats, notes and settings. If the stick is pulled out mid-update, the next start finishes the update.
- Update files are signed and encrypted; the stick still never connects to the internet. You download the file on any computer.
- Claim: "Updates without putting the stick online." Don't promise an update schedule.

## 4. Digital edition (install on your own drive)

- The same Prep Stick can be installed from a download onto a drive you already own (exFAT, NTFS or APFS; FAT32 is refused because of its 4 GB file limit). Run the launcher next to the file and an Install screen walks through it.
- Price and launch timing are not set. Draft copy is fine; don't publish a digital tier or a price until Donn sets the stick price.

## 5. "Read Without the App" folder

- Every stick has a plain folder with the most important articles as web pages: 362 articles, 114 pictures and 11 PDFs (about 70 MB), opened in any browser, no app needed. For a locked-down work computer or one too old to run the model.
- Claim: "Even if the app can't run, the core guides open in any browser."

## 6. Cited answers, explained on first run

- The first time you chat, a card shows how citations work: each answer lists the library passages it came from, and you can open the source.
- More on this in `docs/marketing/cited-answers.md`.

## 7. Self-reliance book pack (optional)

- 62 public domain books published before 1931 on farming, gardening, food storage, carpentry, masonry, blacksmithing, knots, woodcraft, animal care, beekeeping, soap and household skills.
- Every answer that cites one is labeled as a historical book. Medical, poison, spraying, explosive and firearm sections were left out. It ranks below the emergency guides, so those come first.
- Naming rule: say "public domain books published before 1931". Never "Project Gutenberg books", never their name or logo (trademark). The source link inside the app is fine; the site is not.
- Status: draft copy is fine; don't publish it until Donn decides on the old canning sections.

## Still not done (don't claim)

- Code signing on Windows and macOS: until it lands, first launch can show an OS warning. Don't claim "no warnings" or "no setup".
- Prices for the stick and digital edition.
