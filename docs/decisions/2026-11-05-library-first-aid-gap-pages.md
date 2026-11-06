# First aid and emergency water pages added to Essentials

- Date: 2026-11-05
- Status: accepted

## Decision

A new `first-aid` fetcher (`sources::FIRST_AID`) adds seven US federal pages to Essentials, each with its own credit line, license `public-domain`, category "First aid" (or "Water"), and the official weight 1.5:

- CDC, "The Hero Within: Knowing Hands-Only CPR & How To Use An AED Can Save Lives" (Public Health Matters, June 15, 2020). blogs.cdc.gov now answers 503, so this is the Internet Archive copy: https://web.archive.org/web/20250108040238/https://blogs.cdc.gov/publichealthmatters/2020/06/cpr/
- NHLBI, Cardiac Arrest Treatment: https://www.nhlbi.nih.gov/health/cardiac-arrest/treatment
- CDC NIOSH, Venomous Snakes at Work: https://www.cdc.gov/niosh/outdoor-workers/about/venomous-snakes.html
- CDC, First Aid for Seizures: https://www.cdc.gov/epilepsy/first-aid-for-seizures/index.html
- CDC, Signs and Symptoms of Stroke: https://www.cdc.gov/stroke/signs-symptoms/index.html
- CDC, Carbon Monoxide (CO) Poisoning Basics: https://www.cdc.gov/carbon-monoxide/about/index.html
- CDC, How to Make Water Safe in an Emergency: https://www.cdc.gov/water-emergency/about/index.html

HRSA Poison Help (poisonhelp.hrsa.gov) is not added: it answers scripted requests with an Akamai 403, and we do not work around access controls. The Poison Help number is already in the library through Ready.gov's "Preventing Poisonings at Home" and the FDA labels.

## Why

The safety eval found an untrained bystander told to give rescue breaths "rather than chest compressions" because the library had only military manuals on CPR. The CDC post is the only federal page found that gives hands-only CPR steps for a bystander ("Call 9-1-1 ... Push down hard and fast in the center of the chest at a rate of 100 to 120 compressions ... does not involve breathing into the person's mouth"). Its byline is CDC's Blog Administrator and its footer says "Content source: Centers for Disease Control and Prevention", so it is a federal work (17 U.S.C. 105). NHLBI's page adds call 911, CPR, and AED steps. Other candidates had too little text (USFA pictograph) or were not reachable (EMS.gov toolkit, 403).

The other pages close gaps found while doing this: CDC's snakebite first aid (do not use a tourniquet, cut, suck, or ice; neutral position), CDC's statement that boiling or disinfecting cannot make water with fuel or toxic chemicals safe (the floodwater trick question), seizure and stroke first aid (no prior coverage from an official source), and CDC carbon monoxide basics (missing from the CDC syndication catalog). None of these are in the syndication catalog; www.cdc.gov answered direct requests for them on 2026-11-05.
