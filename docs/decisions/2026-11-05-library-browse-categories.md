# Browse categories for each source

- Date: 2026-11-05
- Status: accepted

## Decision

Every fetcher writes a `category` front matter value:

- Army and FEMA manuals: the manual's name, for example "Army Survival Manual (ATP 3-50.21)" or "FEMA Are You Ready? Guide". Chapters are the articles inside it.
- USDA canning guide: "USDA Complete Guide to Home Canning".
- Ready.gov: Water, Food, Emergency kits, Planning, Evacuation and shelter, Power outages, First aid and safety skills, Home fires and safety, Natural disasters, Health, Hazards and attacks, Recovery.
- EPA: Water, Air quality, Mold and flooding.
- CDC: Food and water illness, Animal and insect borne, Vaccine-preventable diseases, Respiratory illness, Infections, Hygiene, Emergencies.
- MedlinePlus: the topic's first health topic group from the XML (for example "Injuries and Wounds"); medical tests are "Medical tests".
- DailyMed: "Medicines".
- WikiMed: the infobox "Specialty" (for example "Critical care medicine"), else the WikiProject Medicine task force tag on the page ("Wikipedia emergency medicine articles ready to translate" gives "Emergency medicine"), else "Encyclopedia".
- Wikipedia: "Encyclopedia".

## Why

The browse view lists packs, then categories, then articles A to Z. Groups should match what a person looks for in an emergency, and should come from the source's own structure where one exists (MedlinePlus groups, manual chapters, WikiMed specialties) so they need no hand upkeep.
