# Seed fixture pack sources

- Date: 2026-11-05
- Status: accepted

## Decision

`fixtures/library/seed` holds six real public-domain pages: Ready.gov Build A Kit, Water, Food, Power Outages; EPA Emergency Disinfection of Drinking Water; MedlinePlus Carbon Monoxide Poisoning (summary, with credit line). Text is verbatim from the page main content, converted with pandoc; links are unwrapped to their text, and images, language switchers, and page navigation are dropped. Typos in the source are kept.

## Why

CDC, FSIS, and FoodSafety.gov pages returned HTTP 403 to curl (Akamai bot block), so EPA and Ready.gov pages stand in for the CDC water and USDA food safety pages the brief suggested. The real fetchers in the later wave need a different approach for cdc.gov.
