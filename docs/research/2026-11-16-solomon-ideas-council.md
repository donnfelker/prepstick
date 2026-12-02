# Council review: product ideas from the Solomon research

- Date: 2026-11-16
- Method: `/maker-council` skill, council session mode, five seats. Inputs: `AGENTS.md`, `docs/research/2026-11-16-solomon-survival-tech.md` (ideas I1 to I11, sizes, costs), `docs/research/2026-11-06-competitors.md`, `docs/plans/2026-11-05-prep-stick-v1.md`, `docs/plans/2026-11-15-stick-updater.md`.
- Not archived to the skill's archive folder: this task allowed writing only this file.

> Simulated council: each take is built from the member's published frameworks and positions, not their actual advice. None of these people has seen Prep Stick or holds an opinion about it.

## The question before the council

Which of the eleven ideas from the Solomon research should Prep Stick do, and when relative to launch? Donn is a solo founder, has not launched, and still has a long pre-launch list: U2 (applying update files) and U3 (building them), the baseline-laptop measurements, signing, a 25-stick pilot, legal review, the storefront, and a price. He wants worldwide maps and a downloadable digital edition.

What is at stake: every pre-launch week spent on a feature is a week later to the first sale. Every feature skipped is a line on Solomon's page that Prep Stick lacks.

## Where things stand (facts the council used)

- The stick's map today is one county (Buncombe, NC). The v1 plan budgets 3 to 7 GB for maps; the Southeast region is extrapolated (about 5.2 GB) and not built.
- Signing is already a v1 gate (Phase 3: "no SmartScreen, Gatekeeper, or antivirus warnings"). The Apple Developer ID and the Windows signing account are open long-lead items in Phase 0.
- U1 is mostly done. U2 must ship on the first sticks, because a launcher that only lists update files can never update itself. U3 includes add-on files and the download page.
- The updater plan already says an empty stick is a Repair with nothing on it. A digital edition is U2 plus U3 plus a new `--install` entry point, a filesystem check, and a store.
- Solomon sells Digital at $39 (30% of the $129 Drive) and ships worldwide maps only in Digital. Their Drive has North America only.

## Seated: Fried, Graham, Bezos, Musk, Naval (council session)

Fried and Graham fit a pre-launch solo founder deciding scope. Bezos fits the long-horizon calls (maps, a second product line, pricing that is hard to undo). Naval fits the digital edition, which is code with no marginal cost. Musk is the designated dissenter on scope: his algorithm starts by deleting requirements, and several of these ideas are requirements copied from a competitor.

---

### Jason Fried: ship the obvious thing

Fried's first question is whether each problem is real today or imagined. Today there are zero customers. Every idea on this list came from reading a competitor's page, and *Rework*'s position on competitors is to underdo them: do less, and do the core part better. Prep Stick's core part is cited answers that work on an 8 GB laptop. The baseline laptop rows in the spike results are still empty. That is the obvious work.

Applied to the list: I1 (cited-answer messaging) is copy and costs a day; do it. I7 (signing) is already on the plan and a stick that throws Gatekeeper warnings breaks the "double-click and it opens" promise; do it. U2 is a must. Everything else waits until real buyers ask. He would put the world map (I2) and the digital edition (I6) after launch. A digital edition is a second product with its own support load: people formatting sticks, FAT32 failures, half-finished downloads, refund disputes. One person carries all of that.

He would also say: charge for the stick from day one at a real price, and do not build a pricing ladder (I9) for a product nobody has bought yet.

**Bottom line:** launch the stick with I1, I7 and U2, and treat the rest as a list to check against what buyers say.

### Paul Graham: make it real for 25 people first

Graham's questions: who exactly wants this, and have you talked to them this week? The pilot batch of 25 sticks with 10 to 20 beta users is the "do things that don't scale" phase, and it is the only source of facts about which of these ideas matter. The council is guessing; the pilot is not.

He would split the ideas by whether they change what a beta user sees on first launch. A beta user who opens Maps, scrolls one inch past the county line and sees a blank screen will remember that. So the world overview (I2) changes the first impression, costs 0.9 GB, and has measured sizes. He would let it in if it fits the schedule after U2. The no-app fallback folder (I4) is cheap and answers the worst support case (the launcher will not run on this computer). The file vault (I3), book packs (I8), converter (I10) and bootable partition (I11) change nothing in week one.

On the digital edition, Graham's "default alive" test cuts in its favor: it has no inventory, no supplier, no shipping, and sells worldwide on day one. He would ask whether it could be the first thing sold, since it takes money sooner. He would also warn that it is easy to mistake building a store and an installer for progress when no one has yet said they want the product.

**Bottom line:** run the pilot before deciding most of this; ship the world overview and the fallback folder if U2 is on time.

### Jeff Bezos: sort one-way doors from two-way doors

Bezos asks which decisions are hard to reverse. Most of this list is two-way doors: a map layer, a converter, a book pack, all removable in the next update file, since U2 makes every stick updatable. Two items are closer to one-way doors. First, what is on the first sticks that cannot be changed later: the frozen update reader (done in U1) and the ability to apply files (U2). Second, the first public price. Once buyers anchor on a stick price and a digital price, raising them is costly. Those two deserve slow thought; the rest deserve fast calls.

Working backwards from the press release: "Prep Stick: an offline AI that shows its sources, with maps of the whole world." The FAQ's hardest question is "Why should I trust an AI in an emergency?" That answer (I1) has to be ready before launch. The second hardest is "Does it work where I live?" For a US buyer outside the Southeast region, the honest answer today is no. The world overview makes the answer "yes, at country and town level, with detail for your area as an add-on." He would do I2 before launch and I5 (region add-ons) as soon as U3 exists.

On the digital edition, he would think in years: what stays true is that buyers want the content fast, cheap, and current. A digital edition plus update files meets all three. He would build it, sell it after the stick, and keep the credit toward a stick (I9) because it turns a $39 buyer into a $129 buyer.

**Bottom line:** world overview before launch, add-ons and the digital edition right after, and spend the slow thinking on the first price.

### Elon Musk: delete the part (dissent)

Musk's first step is to ask who set each requirement. Here, the answer for most items is "Solomon's product page." That is a requirement from a competitor, not from a customer. Delete it until a named buyer asks. That removes I3, I8, I10 and I11 outright. I11 in particular adds a second operating system and breaks the single exFAT partition; he would call it the worst part on the list.

Then he would question the remaining parts. Does the map need our own topo pipeline per US state (part of I5)? The Protomaps planet file plus `pmtiles extract` already gives a region in one command, with no Planetiler run. Use the extract for every region and keep custom topo for the one dev region until buyers ask for contours elsewhere. Does the world layer need terrain to z6 and a second elevation decoder for Terrarium? Delete the terrain for the first version; ship the basemap and the GeoNames gazetteer with English names only, which also deletes the glyph work. That cuts I2 from 1 to 2 weeks to closer to a week.

He would push hardest on the digital edition from the other side: why build hardware first at all? The physical stick needs a supplier, a pilot batch, inventory, and shipping. The digital edition needs U2 and U3, which are required anyway, plus `--install`. If U2 is done, the digital edition is the shorter path to revenue. He would ship it first, or on the same day.

**Bottom line:** delete the copied features, cut I2 to basemap plus gazetteer, use Protomaps extracts for every region, and question whether the stick has to come first.

### Naval Ravikant: the digital edition is the product that scales

Naval's question is whether this earns while you sleep. A physical stick is product, but each unit needs a stick bought, flashed, tested and shipped. A digital edition is code and content: zero marginal cost, sold worldwide, delivered at 3 a.m. That is permissionless leverage, the kind a solo founder should seek.

He would tie the two things Donn wants together. Worldwide maps matter most to buyers outside the US, and those are exactly the buyers a physical stick serves worst (shipping, customs, returns). A digital edition with world maps reaches them. So the order is: world overview on every stick, digital edition with region add-ons, both built on the update file format Donn already has.

His warning is about judgment over effort: the content is public domain, CC and Apache 2.0, so the thing sold is the packaging, the testing and the updates. Do not spend effort on copy protection. Solomon's model (gated downloads, a download window, no DRM) is right, and the research doc's option (a) matches it.

**Bottom line:** build the digital edition on the update format, sell it worldwide with the world map, and skip copy protection.

---

## Where the council disagrees

1. **Stick first or digital first.** Fried and Graham say launch the stick, because the pilot batch is how you learn which hardware breaks, and "plug in, nothing installed" is the promise. Musk and Naval say the digital edition is the shorter path to money, with no inventory, and U2 and U3 are required anyway. The real trade-off: learning from controlled hardware (25 known sticks) versus reach and cash with less control (any stick, any filesystem, any download). What would settle it: count the pre-launch tasks each path needs that the other does not. The stick alone needs the supplier, pilot and production order. Digital alone needs `--install`, the filesystem check, resumable downloads and signed URLs. If U2 lands and the stick supplier is still weeks out, digital first wins on time.

2. **World overview before or after launch.** Fried says after; a feature buyers have not asked for is a guess. Bezos and Graham say before, because a blank map outside one region is a first-impression defect and the answer to "does it work where I live?" What would settle it: the pilot. Ask 10 beta users to find their own town on the map; if most fall outside the shipped region, I2 is a defect, not a feature.

3. **How much map to build.** Musk would cut terrain, glyphs and per-state topo, and use Protomaps extracts everywhere. The research doc's plan includes terrain to z6, a Terrarium decoder and state topo packs. The trade-off: one generic map fast versus the topo and flood features that set Prep Stick apart from Solomon's pan-and-zoom maps. What would settle it: whether buyers in the pilot use contours, flood zones and "Ask about this spot," or only pan and search.

4. **Pricing now or later.** Fried says set one stick price and nothing else. Bezos says the first price is a one-way door, so design the ladder (stick, digital at about 30%, credit toward a stick) before the first price goes public, even if digital sells later. Both agree the stick price must be set before launch.

## Verdicts

Effort is for one person, in focused days or weeks, and assumes U2 and U3 are done where noted.

| # | Idea | Verdict | Why | Main risk | Effort |
|---|---|---|---|---|---|
| I1 | Cited-answer messaging (product page, first-run screen) | Do before launch | Answers Solomon's "AI makes things up" line, which every buyer will have heard. Copy only. | Copy that drifts into medical or survival claims; it needs the legal review already planned. | 1 to 2 days |
| I2 | World overview map (planet z0 to z8, gazetteer) | Do before launch, cut down, after U2 | A blank map outside one region is a first-impression defect. 0.9 GB fits. It is also the base layer region add-ons sit on. Ship basemap plus GeoNames with English-name labels; leave terrain z0 to z6 and the Terrarium decoder for later. | Map tools ("Ask about this spot", flood, directions) answering as if a regional pack exists. Needs clear "no detailed map here" states. | about 1 week cut down; 1 to 2 weeks as written |
| I3 | Encrypted file vault | Do after launch | A real gap (private papers), but no buyer has asked, and it adds to the lock's surface. | A crypto or recovery bug that loses a user's only copy of a document. | 3 to 5 days |
| I4 | No-app fallback folder | Do before launch if U2 and I2 are on time | Cheap, matches the trust pitch, and covers the worst support case (the launcher will not run on this computer). | Fallback content falling out of step with the library; keep it to a short fixed set. | 2 to 3 days |
| I5 | Map region add-ons | Do after launch, right after U3 | Needs add-on files (U3). Start with Protomaps extracts per region; add our topo per US state only when buyers ask for contours and flood zones in their state. | Support load from many regions and sizes; RAM limits on routing past one or two states. | about 1 week for Protomaps regions; state topo is weeks |
| I6 | Digital edition ("Prep Stick Maker") | Do after launch, as the first post-launch release (council split, see below) | Mostly U2 (Repair on an empty stick) plus U3; reaches buyers abroad with no shipping. | Support for formatting, FAT32, interrupted downloads, and refunds on a product the buyer assembles. | 1 to 2 weeks on top of U2 and U3, plus the store |
| I7 | Code signing and notarization | Do before launch; start the accounts this week | Already a v1 gate. Apple enrollment and Windows signing take weeks of lead time. Required again for I6. | Lead time slipping the launch date. | 1 to 3 days of work; weeks of waiting |
| I8 | Self-reliance book packs | Do after launch | Widens the library toward Solomon's strength, but curation and per-book license records are slow, and it does not change first-week use. | Old texts with dangerous or outdated advice; needs the same source rules as the library. | 2 to 3 weeks |
| I9 | Pricing tiers | Before launch: set the stick price and sketch the ladder. After launch: publish the digital tier with I6 | The first price is hard to undo, so decide the ladder once. Credit toward a stick turns digital buyers into stick buyers. | Anchoring the stick price too low by announcing a cheap digital tier first. | 1 to 2 days of decision |
| I10 | Unit converter and timer | Don't do (revisit if pilot users ask) | Copied from a competitor with no buyer request; the host computer and phone already have both. | Small, but every feature is support and test surface. | 1 to 2 days |
| I11 | Bootable Linux partition | Don't do | Breaks the single exFAT layout, needs Secure Boot off, and adds a second OS to maintain. Every seat agreed. | Bricked or confusing boots, support load. | weeks, then ongoing |

## Worldwide maps and the digital edition

**Should they happen?** Yes, both. They are one plan: the world overview goes on every stick, region add-ons ride on the update file format, and the digital edition is the same format installed onto an empty stick. Worldwide maps matter most to buyers outside the US, and those buyers are the ones a shipped stick serves worst, so the digital edition is how worldwide maps reach the people who want them.

**Order relative to launch:**

1. Now: start the Apple Developer ID and Windows signing accounts (I7). Set the stick price and sketch the price ladder (I9).
2. Before launch: U2, then the cut-down world overview (I2), then I1 copy and, if time allows, the fallback folder (I4). Build U2's Repair so it works on an empty volume, with the filesystem check (exFAT, NTFS, APFS; refuse FAT32). That keeps `--install` small later.
3. Launch the stick.
4. First release after launch: U3 add-on files, Protomaps region add-ons (I5), then the digital edition (I6) with the digital price and the credit toward a stick (I9).
5. Later, on buyer demand: terrain for the world layer, state topo packs, the file vault (I3), book packs (I8).

**The split:** Musk and Naval would sell the digital edition first or on launch day, since it has no inventory and needs mostly the U2 and U3 work that must happen anyway. Fried and Graham would launch the stick first. The chair sides with stick first, for two reasons: the 25-stick pilot is the only controlled test of the "plug in and it works" promise on real hardware, and a solo founder should not open two support lines (stick buyers and people building their own sticks) on the same day. The tripwire below decides whether to flip that.

## Chair's synthesis

Prep Stick's binding constraint is time to a working, signed, updatable stick in buyers' hands. The council's strongest shared point is that U2 and signing are required either way, and that most of the digital edition is already inside U2 and U3. So the cheapest path to Donn's two goals is to build those pieces once, in the right shape, and ship the stick on them.

- **Do:**
  - Start both signing enrollments this week; their lead time is the most likely thing to slip launch.
  - Finish U2 with Repair-on-empty and the filesystem check built in, so `--install` is a thin entry point later.
  - Build the world overview cut down to basemap z0 to z8 plus GeoNames with English names, and add "no detailed map here" states to the map tools.
  - Write the I1 copy and run it through the planned legal review.
- **Tripwire (Musk's warning):** if U2 is done and the stick supplier or pilot is still more than three weeks out, sell the digital edition first. The work is the same; only the order changes.
- **Tripwire (Fried's warning):** if the pilot shows support questions about formatting, starting, or FAT32 taking more than a few hours a week, delay the digital edition until the stick's own support is quiet.
- **Next:** `/decide` on "stick first or digital first" once U2 has a date, and a decision record for the map budget change and each new map data source (Protomaps, GeoNames), as `AGENTS.md` requires.
