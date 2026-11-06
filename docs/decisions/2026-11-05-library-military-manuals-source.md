# Military manuals come from Internet Archive copies of the official PDFs

- Date: 2026-11-05
- Status: superseded by 2026-11-05-library-current-manuals-only.md (manual list); source and credit rules still apply

## Decision

The Army manuals in Essentials are ATP 3-50.21 Survival (2018), FM 21-76 Survival (1992), ATP 4-02.11 Casualty Response, Tactical Combat Casualty Care, and First Aid (March 2026, supersedes TC 4-02.1), and FM 4-25.11 First Aid (2002 with Change 1, 2004). Their PDFs are downloaded from public-domain items on archive.org, and each article's `source_url` is that archive.org file. Each credit line names Headquarters, Department of the Army, the manual number, and its date. Only manuals whose cover says "Approved for public release; distribution is unlimited" are included (checked by hand on each PDF).

## Why

armypubs.army.mil did not accept connections from the build machine (connect timeout), and the FAS mirror (irp.fas.org) answers with an AWS WAF bot challenge (`x-amzn-waf-action: challenge`). We do not work around access controls. The Internet Archive copies are the official PDFs, and archive.org offers them through its public download and metadata API. Works of the US Army are public domain (17 U.S.C. 105).

FM 21-76 and FM 4-25.11 are superseded by ATP 3-50.21 and ATP 4-02.11. We keep them because the plan names FM 21-76 and because the older manuals cover topics (plants, animals, sea survival) the newer ones cut. Their titles carry the year, so a reader can see which is current.

## Follow-up

If armypubs.army.mil becomes reachable, switch `source_url` to the official links. Review whether keeping superseded first aid guidance (FM 4-25.11) is safe after the Phase 3 eval.
