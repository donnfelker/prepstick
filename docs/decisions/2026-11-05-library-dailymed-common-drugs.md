# DailyMed drug labels: a fixed list of common drugs via openFDA

- Date: 2026-11-05
- Status: accepted

## Decision

`library-build fetch dailymed` reads `tools/library-build/data/common-drugs.txt` (about 230 names): the most prescribed US generics following the ClinCalc DrugStats Top 300 ranking (built from AHRQ's Medical Expenditure Panel Survey), common home OTC medicines, and a few preparedness drugs (potassium iodide, naloxone, epinephrine, activated charcoal). For each name it asks the openFDA drug label API for the newest prescription label and the newest OTC label with that exact generic name, and writes one article per label with its DailyMed link (`https://dailymed.nlm.nih.gov/dailymed/drugInfo.cfm?setid=<set_id>`). Only these sections are kept: boxed warning, purpose, uses, dosage and directions, dosage forms, contraindications, the OTC "do not use", "ask a doctor", "when using", and "stop use" sections, warnings and precautions, pregnancy, keep out of reach of children, drug interactions, overdose, and active ingredient. Each section is cut at 6,000 characters on a sentence boundary with a note pointing to the full label.

## Why

All of DailyMed is over 150,000 labels, most of them repackager duplicates. A person in an emergency needs the drugs most households actually have. Usage ranking from federal survey data is defensible and easy to update. openFDA serves the same SPL labels as DailyMed as JSON with named sections, so no SPL XML parsing is needed. FDA labeling text is public domain. MedlinePlus drug pages are not used: they are ASHP monographs, which are licensed.
