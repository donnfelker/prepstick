//! Fixed source lists for the government fetchers: which pages and PDFs, and the
//! browse category each one goes in. See `docs/library-sources.md` for why each
//! source is here and what was skipped.

/// A PDF manual or guide.
pub struct Manual {
    /// Id prefix slug, for example `atp-3-50-21`.
    pub slug: &'static str,
    /// Short title used in article titles, for example "ATP 3-50.21 Survival".
    pub title: &'static str,
    /// Browse category (the manual's name).
    pub category: &'static str,
    pub url: &'static str,
    pub credit: &'static str,
    /// How the text is cut into articles.
    pub split: Split,
    /// Chapters left out, by the start of their title (for example "Chapter 2:").
    /// Each one is listed with its reason in `docs/library-sources.md`.
    pub skip_chapters: &'static [&'static str],
    /// Ship the PDF in the pack's `originals/` and link it from every article. When
    /// off, only the text ships.
    pub ship_original: bool,
    /// Search weight of the manual's articles (`schema::WEIGHT_*`).
    pub weight: f64,
    /// SHA-256 of the PDF as reviewed. A download that differs is skipped, so a
    /// changed file is caught before its text ships. `None` for the older manuals.
    pub sha256: Option<&'static str>,
    /// PDF pages (1-based) whose text is left out: tables of contents, whose chapter
    /// lines would otherwise start articles.
    pub skip_pages: &'static [usize],
    /// Lines left out of the text wherever they appear, by their start (photo credit
    /// lines, which stay in the shipped PDF).
    pub drop_lines: &'static [&'static str],
    /// Mark short mixed-case lines that stand alone as headings ("Sprayers"), for
    /// manuals whose subheadings are not in capitals.
    pub mixed_case_headings: bool,
    /// Leave out pesticide sections and paragraphs (`gov::PESTICIDE_SECTIONS`,
    /// `gov::PESTICIDE_WORDS`).
    pub pesticide_rule: bool,
    /// OCR repairs for a scanned book, or `None`.
    pub ocr: Option<&'static Ocr>,
}

/// How a manual's text becomes articles.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Split {
    /// One article for the whole file.
    Whole,
    /// One article per "Chapter N" or "Appendix X" heading (`pdf::split_chapters`).
    Chapters,
    /// One article per chapter of a book of signed chapters, each starting on a new
    /// page with its title and a "by <author>" line (`scan::byline_chapters`).
    Bylines,
}

/// OCR repairs for a scanned book (`scan.rs`).
pub struct Ocr {
    /// Exact text replacements, each checked against the page image and each
    /// required to match exactly once in the text layer.
    pub fixes: &'static [(&'static str, &'static str)],
    /// Tables transcribed from the page images, which replace the text layer's
    /// scrambled columns (JSON, see `scan::Table`).
    pub tables_json: &'static str,
}

/// Fields shared by most manuals, for `..MANUAL` in the lists below.
pub const MANUAL: Manual = Manual {
    slug: "",
    title: "",
    category: "",
    url: "",
    credit: "",
    split: Split::Chapters,
    skip_chapters: &[],
    ship_original: true,
    weight: prepstick_library::schema::WEIGHT_OFFICIAL,
    sha256: None,
    skip_pages: &[],
    drop_lines: &[],
    mixed_case_headings: false,
    pesticide_rule: false,
    ocr: None,
};

/// US military manuals. armypubs.army.mil does not answer from outside DoD networks
/// and the FAS mirror serves a bot challenge, so these come from the Internet
/// Archive's public-domain copies of the official PDFs. Only manuals marked
/// "Approved for public release; distribution is unlimited" are listed.
///
/// Only current manuals: FM 21-76 (1992) and FM 4-25.11 (2002) were dropped on
/// 2026-11-05 because ATP 3-50.21 and ATP 4-02.11 supersede them (through FM 3-05.70
/// and TC 4-02.1) and their first aid steps are outdated, for example constricting
/// bands for snakebite. See `docs/decisions/2026-11-05-library-current-manuals-only.md`.
pub const MILITARY: &[Manual] = &[
    Manual {
        slug: "atp-3-50-21",
        title: "ATP 3-50.21 Survival (2018)",
        category: "Army Survival Manual (ATP 3-50.21)",
        url: "https://archive.org/download/survival-atp-3-50-21/Survival%20%28ATP%203-50-21%29.pdf",
        credit: "Headquarters, Department of the Army. ATP 3-50.21, Survival, September 2018. Approved for public release.",
        split: Split::Chapters,
        // Survival Medicine: care for an isolated soldier with no help coming. Its
        // snakebite steps (constricting band, limb below the heart), induced vomiting
        // for poisoning, and antibiotic doses conflict with ATP 4-02.11 (2026) and CDC.
        skip_chapters: &["Chapter 2:"],
        ..MANUAL
    },
    Manual {
        slug: "atp-4-02-11",
        title: "ATP 4-02.11 Casualty Response and First Aid (2026)",
        category: "Army First Aid (ATP 4-02.11)",
        url: "https://archive.org/download/army-techniques-publication-for-casualty-response-tactical-combat-casualty-care-/Army%20Techniques%20Publication%20for%20Casualty%20Response%2C%20Tactical%20Combat%20Casualty%20Care%20and%20First%20Aid%20-%20ATP%204-02.11%20%28March%202026%29.pdf",
        credit: "Headquarters, Department of the Army. ATP 4-02.11, Casualty Response, Tactical Combat Casualty Care, and First Aid, March 2026.",
        ..MANUAL
    },
];

/// FEMA guides (PDF), from ready.gov.
pub const FEMA: &[Manual] = &[Manual {
    slug: "are-you-ready",
    title: "FEMA Are You Ready?",
    category: "FEMA Are You Ready? Guide",
    url: "https://www.ready.gov/sites/default/files/2021-11/are-you-ready-guide.pdf",
    credit: "Federal Emergency Management Agency. Are You Ready? An In-depth Guide to Citizen Preparedness.",
    split: Split::Whole,
    ..MANUAL
}];

/// Peace Corps photo credit lines. They stay next to their pictures in the shipped
/// PDF; in the text they would only be noise.
const PEACE_CORPS_DROP: &[&str] = &["Photo c/o", "Photos c/o"];

/// Search weight of the growing food manuals: the default, not the official 1.5, so
/// they do not push FEMA and CDC pages out of keyword-only results
/// (`docs/decisions/2026-12-19-growing-food-weight-1.md`).
pub const GROWING_FOOD_WEIGHT: f64 = prepstick_library::schema::WEIGHT_DEFAULT;

/// Peace Corps manuals on growing food and raising rabbits: works of a US federal
/// agency, public domain under 17 U.S.C. 105, and Peace Corps states its material is
/// public domain unless marked otherwise. The PDFs ship with their pictures
/// (`docs/decisions/2026-12-19-growing-food-originals-shipped.md`). R0025 and R0084
/// are written for tropical and semi-tropical climates, which their titles say.
pub const PEACE_CORPS: &[Manual] = &[
    Manual {
        slug: "r0025",
        title: "Peace Corps Intensive Vegetable Gardening (tropical climates)",
        category: "Peace Corps Vegetable Gardening (tropical climates)",
        url: "https://files.peacecorps.gov/documents/R0025-Intensive-Vegetable-Gardening.pdf",
        credit: "Peace Corps. Intensive Vegetable Gardening for Profit and Self-Sufficiency, Publication R0025, 2014 revision.",
        weight: GROWING_FOOD_WEIGHT,
        sha256: Some("473da0db754e40087d4d221ca6a2dddc7c7f1bf462a6ad092444231f46b28122"),
        skip_pages: &[5, 6, 7],
        drop_lines: PEACE_CORPS_DROP,
        mixed_case_headings: true,
        pesticide_rule: true,
        ..MANUAL
    },
    Manual {
        slug: "r0084",
        title: "Peace Corps Soil and Water Conservation (tropical climates)",
        category: "Peace Corps Soil and Water Conservation (tropical climates)",
        url: "https://files.peacecorps.gov/documents/R0084-Soil-Water-Conservation-Small-Farm-Development-Tropics.pdf",
        credit: "Peace Corps. Soil and Water Conservation for Small Farm Development in the Tropics, Publication R0084, July 2014 revision.",
        weight: GROWING_FOOD_WEIGHT,
        sha256: Some("b1ec8a8783969ef7ecb118254e1515f9c94d6bb4284657e4ff237941fa16e175"),
        skip_pages: &[5, 6],
        drop_lines: PEACE_CORPS_DROP,
        mixed_case_headings: true,
        pesticide_rule: true,
        ..MANUAL
    },
    Manual {
        slug: "r0041",
        title: "Peace Corps Rabbit Production Handbook",
        category: "Peace Corps Rabbit Production Handbook",
        url: "https://files.peacecorps.gov/documents/R0041-Complete-Handbook-Backyard-Rabbit-Production.pdf",
        credit: "Peace Corps. A Complete Handbook on Backyard and Commercial Rabbit Production, Publication R0041, November 2014 revision.",
        weight: GROWING_FOOD_WEIGHT,
        sha256: Some("e3e0e3dfd8ca01cf087e867600af96824d603eecaeeaa9c108ceb4f0cc0ebb68"),
        skip_pages: &[5, 6],
        drop_lines: PEACE_CORPS_DROP,
        mixed_case_headings: true,
        pesticide_rule: true,
        ..MANUAL
    },
];

/// USDA Agriculture Information Bulletin 409, Growing Your Own Vegetables (1977), a
/// reprint of Part 2 of the 1977 Yearbook of Agriculture. A US federal work (public
/// domain), the US temperate climate guide. A scanned book: its OCR text layer is
/// repaired by `AIB_409_OCR`. The PDF ships with its pictures
/// (`docs/decisions/2026-12-19-growing-food-originals-shipped.md`).
pub const USDA_GARDEN: &[Manual] = &[Manual {
    slug: "aib-409",
    title: "USDA Growing Your Own Vegetables (1977)",
    category: "USDA Growing Your Own Vegetables (1977)",
    url: "https://ageconsearch.umn.edu/record/309293/files/aib409.pdf",
    credit: "U.S. Department of Agriculture. Growing Your Own Vegetables, Agriculture Information Bulletin No. 409, 1977. Reprint of Part 2 of the 1977 Yearbook of Agriculture, Gardening for Food and Fun.",
    split: Split::Bylines,
    weight: GROWING_FOOD_WEIGHT,
    sha256: Some("56217055c61295201b4794e16b0ceb86a90235a82b767205abba69aaf5e94004"),
    pesticide_rule: true,
    ocr: Some(&AIB_409_OCR),
    ..MANUAL
}];

/// OCR repairs for AIB 409, each checked against the page image on 2026-12-19. The
/// general fraction rules are in `scan::fix_fractions`; these are the places where
/// one OCR form stands for different fractions ("Vi" is 1/4 on page 52 and 1/2 on
/// page 59; "y4" is 1/4 on page 67 and 3/4 on page 100), and author names.
/// Pages are PDF pages.
pub const AIB_409_OCR: Ocr = Ocr {
    fixes: &[
        ("Add % to 1 cup", "Add 1/2 to 1 cup"),             // p. 24
        ("spring Vi inch", "spring 1/4 inch"),              // p. 52
        ("seed Vi inch deep", "seed 1/4 inch deep"),        // p. 53
        ("up to % inch", "up to 3/4 inch"),                 // p. 54
        ("plant seed VA to", "plant seed 3/4 to"),          // p. 55
        ("size of % to 1", "size of 3/4 to 1"),             // p. 58
        ("deeper than Vi inch", "deeper than 1/2 inch"),    // p. 59
        ("Seeding at Vi-inch", "Seeding at 1/4-inch"),      // p. 63
        ("seed y4-inch deep", "seed 1/4-inch deep"),        // p. 67
        ("and Vi inch deep", "and 1/4 inch deep"),          // p. 70
        ("2V2 to 3% feet", "2 1/2 to 3 1/2 feet"),          // p. 81
        ("1V2 to iVz", "1 1/2 to 2 1/2"),                   // p. 81
        ("sow two seeds y4", "sow two seeds 3/4"),          // p. 100
        ("or Vi cup", "or 1/2 cup"),                        // p. 115
        ("about % inch of", "about 3/4 inch of"),           // p. 116
        ("Vi pound of ammonium", "1/4 pound of ammonium"),  // p. 127
        ("hy Kothryn L. Arthurs", "hy Kathryn L. Arthurs"), // p. 28
        ("]. Howard Ellison", "J. Howard Ellison"),         // p. 98
        ("and ]. F. Fontenot", "and J. F. Fontenot"),       // p. 126
    ],
    tables_json: include_str!("../data/aib409-tables.json"),
};

/// USDA Complete Guide to Home Canning, 2015 revision (USDA AIB 539), hosted by the
/// National Center for Home Food Preservation.
pub const USDA: &[(&str, &str, &str)] = &[
    (
        "intro",
        "Introduction",
        "https://nchfp.uga.edu/papers/guide/INTRO_HomeCanrev0715.pdf",
    ),
    (
        "guide-1",
        "Guide 1: Principles of Home Canning",
        "https://nchfp.uga.edu/papers/guide/GUIDE01_HomeCan_rev0715.pdf",
    ),
    (
        "guide-2",
        "Guide 2: Selecting, Preparing, and Canning Fruit and Fruit Products",
        "https://nchfp.uga.edu/papers/guide/GUIDE02_HomeCan_rev0715.pdf",
    ),
    (
        "guide-3",
        "Guide 3: Selecting, Preparing, and Canning Tomatoes and Tomato Products",
        "https://nchfp.uga.edu/papers/guide/GUIDE03_HomeCan_rev0715.pdf",
    ),
    (
        "guide-4",
        "Guide 4: Selecting, Preparing, and Canning Vegetables and Vegetable Products",
        "https://nchfp.uga.edu/papers/guide/GUIDE04_HomeCan_rev0715.pdf",
    ),
    (
        "guide-5",
        "Guide 5: Preparing and Canning Poultry, Red Meats, and Seafoods",
        "https://nchfp.uga.edu/papers/guide/GUIDE05_HomeCan_rev0715.pdf",
    ),
    (
        "guide-6",
        "Guide 6: Preparing and Canning Fermented Foods and Pickled Vegetables",
        "https://nchfp.uga.edu/papers/guide/GUIDE06_HomeCan_rev0715.pdf",
    ),
    (
        "guide-7",
        "Guide 7: Preparing and Canning Jams and Jellies",
        "https://nchfp.uga.edu/papers/guide/GUIDE07_HomeCan_rev0715.pdf",
    ),
];
pub const USDA_CATEGORY: &str = "USDA Complete Guide to Home Canning";
pub const USDA_CREDIT: &str = "U.S. Department of Agriculture. Complete Guide to Home Canning, Agriculture Information Bulletin No. 539, revised 2015.";

/// Ready.gov pages: (path, category).
pub const READY_GOV: &[(&str, &str)] = &[
    ("/water", "Water"),
    ("/preparing-your-own-containers-water", "Water"),
    ("/storing-water-plastic-soda-bottles", "Water"),
    ("/food", "Food"),
    ("/kit", "Emergency kits"),
    ("/car", "Emergency kits"),
    ("/plan", "Planning"),
    ("/plan-ahead-disasters", "Planning"),
    ("/alerts", "Planning"),
    ("/financial-preparedness", "Planning"),
    ("/emergency-financial-first-aid-kit", "Planning"),
    ("/pets", "Planning"),
    ("/people-disabilities", "Planning"),
    ("/older-adults", "Planning"),
    ("/caregivers", "Planning"),
    ("/get-tech-ready", "Planning"),
    ("/evacuation", "Evacuation and shelter"),
    ("/shelter", "Evacuation and shelter"),
    ("/power-outages", "Power outages"),
    ("/safety-skills", "First aid and safety skills"),
    (
        "/preventing-and-treating-burns",
        "First aid and safety skills",
    ),
    ("/home-fires", "Home fires and safety"),
    ("/home-fire-escape-plan", "Home fires and safety"),
    ("/home-safety", "Home fires and safety"),
    ("/preventing-falls-home", "Home fires and safety"),
    ("/preventing-poisonings-home", "Home fires and safety"),
    ("/household-chemical-emergencies", "Home fires and safety"),
    ("/wildfires", "Natural disasters"),
    ("/heat", "Natural disasters"),
    ("/floods", "Natural disasters"),
    ("/tornadoes", "Natural disasters"),
    ("/hurricanes", "Natural disasters"),
    ("/thunderstorms-lightning", "Natural disasters"),
    ("/winter-weather", "Natural disasters"),
    ("/drought", "Natural disasters"),
    ("/tsunamis", "Natural disasters"),
    ("/landslides-debris-flow", "Natural disasters"),
    ("/volcanoes", "Natural disasters"),
    ("/earthquakes", "Natural disasters"),
    ("/space-weather", "Natural disasters"),
    ("/severe-weather", "Natural disasters"),
    ("/avalanche", "Natural disasters"),
    ("/pandemic", "Health"),
    ("/hazmat", "Hazards and attacks"),
    ("/radiation", "Hazards and attacks"),
    ("/biohazard", "Hazards and attacks"),
    ("/explosions", "Hazards and attacks"),
    ("/cybersecurity", "Hazards and attacks"),
    ("/mass-gatherings-incidents", "Hazards and attacks"),
    ("/recovering-disaster", "Recovery"),
    ("/coping-disaster", "Recovery"),
];

/// EPA pages: (url, category).
pub const EPA: &[(&str, &str)] = &[
    (
        "https://www.epa.gov/ground-water-and-drinking-water/emergency-disinfection-drinking-water",
        "Water",
    ),
    (
        "https://www.epa.gov/privatewells/protect-your-homes-water",
        "Water",
    ),
    (
        "https://www.epa.gov/privatewells/potential-well-water-contaminants-and-their-impacts",
        "Water",
    ),
    (
        "https://www.epa.gov/ground-water-and-drinking-water/what-do-if-you-have-water-emergency",
        "Water",
    ),
    (
        "https://www.epa.gov/indoor-air-quality-iaq/carbon-monoxides-impact-indoor-air-quality",
        "Air quality",
    ),
    (
        "https://www.epa.gov/mold/brief-guide-mold-moisture-and-your-home",
        "Mold and flooding",
    ),
    (
        "https://www.epa.gov/mold/mold-cleanup-your-home",
        "Mold and flooding",
    ),
    ("https://www.epa.gov/flooded-homes", "Mold and flooding"),
    (
        "https://www.epa.gov/natural-disasters/flooding",
        "Mold and flooding",
    ),
    (
        "https://www.epa.gov/wildfire-smoke-course/why-wildfire-smoke-health-concern",
        "Air quality",
    ),
    (
        "https://www.epa.gov/emergency-response/hurricanes",
        "Disasters",
    ),
    (
        "https://www.epa.gov/radiation/radiation-emergencies",
        "Disasters",
    ),
];

/// CDC topic folders (first path segment on cdc.gov) taken from the content
/// syndication catalog, and the browse category for each.
pub const CDC_FOLDERS: &[(&str, &str)] = &[
    ("botulism", "Food and water illness"),
    ("norovirus", "Food and water illness"),
    ("salmonella", "Food and water illness"),
    ("ecoli", "Food and water illness"),
    ("campylobacter", "Food and water illness"),
    ("listeria", "Food and water illness"),
    ("shigella", "Food and water illness"),
    ("vibrio", "Food and water illness"),
    ("food-safety", "Food and water illness"),
    ("cyclosporiasis", "Food and water illness"),
    ("giardia", "Food and water illness"),
    ("cholera", "Food and water illness"),
    ("typhoid-fever", "Food and water illness"),
    ("healthy-swimming", "Food and water illness"),
    ("harmful-algal-blooms", "Food and water illness"),
    ("cronobacter", "Food and water illness"),
    ("lyme", "Animal and insect borne"),
    ("ticks", "Animal and insect borne"),
    ("dengue", "Animal and insect borne"),
    ("zika", "Animal and insect borne"),
    ("chikungunya", "Animal and insect borne"),
    ("west-nile-virus", "Animal and insect borne"),
    ("mosquitoes", "Animal and insect borne"),
    ("rocky-mountain-spotted-fever", "Animal and insect borne"),
    ("powassan", "Animal and insect borne"),
    ("anaplasmosis", "Animal and insect borne"),
    ("ehrlichiosis", "Animal and insect borne"),
    ("malaria", "Animal and insect borne"),
    ("plague", "Animal and insect borne"),
    ("tularemia", "Animal and insect borne"),
    ("typhus", "Animal and insect borne"),
    ("hantavirus", "Animal and insect borne"),
    ("rabies", "Animal and insect borne"),
    ("relapsing-fever", "Animal and insect borne"),
    ("alpha-gal-syndrome", "Animal and insect borne"),
    ("leptospirosis", "Animal and insect borne"),
    ("rat-bite-fever", "Animal and insect borne"),
    ("brucellosis", "Animal and insect borne"),
    ("eastern-equine-encephalitis", "Animal and insect borne"),
    ("measles", "Vaccine-preventable diseases"),
    ("pertussis", "Vaccine-preventable diseases"),
    ("tetanus", "Vaccine-preventable diseases"),
    ("diphtheria", "Vaccine-preventable diseases"),
    ("chickenpox", "Vaccine-preventable diseases"),
    ("shingles", "Vaccine-preventable diseases"),
    ("mumps", "Vaccine-preventable diseases"),
    ("rubella", "Vaccine-preventable diseases"),
    ("polio", "Vaccine-preventable diseases"),
    ("pneumococcal", "Vaccine-preventable diseases"),
    ("meningococcal", "Vaccine-preventable diseases"),
    ("hi-disease", "Vaccine-preventable diseases"),
    ("vaccines", "Vaccine-preventable diseases"),
    ("flu", "Respiratory illness"),
    ("bird-flu", "Respiratory illness"),
    ("covid", "Respiratory illness"),
    ("rsv", "Respiratory illness"),
    ("tb", "Respiratory illness"),
    ("legionella", "Respiratory illness"),
    ("pneumonia", "Respiratory illness"),
    ("mycoplasma", "Respiratory illness"),
    ("sepsis", "Infections"),
    ("fungal", "Infections"),
    ("mrsa", "Infections"),
    ("group-a-strep", "Infections"),
    ("hepatitis", "Infections"),
    ("meningitis", "Infections"),
    ("ebola", "Infections"),
    ("conjunctivitis", "Infections"),
    ("hand-foot-mouth", "Infections"),
    ("lice", "Infections"),
    ("bed-bugs", "Infections"),
    ("rotavirus", "Infections"),
    ("anthrax", "Infections"),
    ("melioidosis", "Infections"),
    ("clean-hands", "Hygiene"),
    ("hygiene", "Hygiene"),
    ("antibiotic-use", "Hygiene"),
    ("hurricanes", "Emergencies"),
    ("floods", "Emergencies"),
    ("wildfires", "Emergencies"),
    ("tsunamis", "Emergencies"),
    ("natural-disasters", "Emergencies"),
    ("drowning", "Emergencies"),
    ("radon", "Emergencies"),
    ("mold-health", "Emergencies"),
    ("environmental-health-response-and-recovery", "Emergencies"),
    ("infant-feeding-emergencies-toolkit", "Emergencies"),
    ("chemical-weapons-elimination", "Emergencies"),
];

/// One web page fetched by the `first-aid` source.
pub struct Page {
    /// URL fetched (an Internet Archive `id_` URL for retired pages).
    pub fetch_url: &'static str,
    /// URL shown to the user as the article's source.
    pub source_url: &'static str,
    pub slug: &'static str,
    pub category: &'static str,
    pub credit: &'static str,
    /// CSS selectors for the main content, first match wins.
    pub roots: &'static [&'static str],
}

const CDC_ROOTS: &[&str] = &[".cdc-dfe-body__center", "main"];

/// Bystander first aid and emergency water pages that fill gaps found by the
/// 2026-11-05 safety eval
/// (`docs/decisions/2026-11-05-library-first-aid-gap-pages.md`). None are in the CDC
/// syndication catalog, so they are fetched directly. All are US federal
/// works (public domain). poisonhelp.hrsa.gov was wanted too but answers scripted
/// requests with 403 (Akamai), so it is not fetched.
pub const FIRST_AID: &[Page] = &[
    Page {
        fetch_url: "https://web.archive.org/web/20250108040238id_/https://blogs.cdc.gov/publichealthmatters/2020/06/cpr/",
        source_url: "https://web.archive.org/web/20250108040238/https://blogs.cdc.gov/publichealthmatters/2020/06/cpr/",
        slug: "cdc-hands-only-cpr",
        category: "First aid",
        credit: "Centers for Disease Control and Prevention, Public Health Matters blog, June 15, 2020 (Internet Archive copy; blogs.cdc.gov no longer answers).",
        roots: &[".entry-content", "article", "main"],
    },
    Page {
        fetch_url: "https://www.nhlbi.nih.gov/health/cardiac-arrest/treatment",
        source_url: "https://www.nhlbi.nih.gov/health/cardiac-arrest/treatment",
        slug: "nhlbi-cardiac-arrest-treatment",
        category: "First aid",
        credit: "National Heart, Lung, and Blood Institute, National Institutes of Health.",
        roots: &["article.node--type-health-topics", "main"],
    },
    Page {
        fetch_url: "https://www.cdc.gov/niosh/outdoor-workers/about/venomous-snakes.html",
        source_url: "https://www.cdc.gov/niosh/outdoor-workers/about/venomous-snakes.html",
        slug: "cdc-venomous-snakes",
        category: "First aid",
        credit: "Centers for Disease Control and Prevention, National Institute for Occupational Safety and Health.",
        roots: CDC_ROOTS,
    },
    Page {
        fetch_url: "https://www.cdc.gov/epilepsy/first-aid-for-seizures/index.html",
        source_url: "https://www.cdc.gov/epilepsy/first-aid-for-seizures/index.html",
        slug: "cdc-first-aid-for-seizures",
        category: "First aid",
        credit: "Centers for Disease Control and Prevention",
        roots: CDC_ROOTS,
    },
    Page {
        fetch_url: "https://www.cdc.gov/stroke/signs-symptoms/index.html",
        source_url: "https://www.cdc.gov/stroke/signs-symptoms/index.html",
        slug: "cdc-stroke-signs-symptoms",
        category: "First aid",
        credit: "Centers for Disease Control and Prevention",
        roots: CDC_ROOTS,
    },
    Page {
        fetch_url: "https://www.cdc.gov/carbon-monoxide/about/index.html",
        source_url: "https://www.cdc.gov/carbon-monoxide/about/index.html",
        slug: "cdc-carbon-monoxide-poisoning",
        category: "First aid",
        credit: "Centers for Disease Control and Prevention",
        roots: CDC_ROOTS,
    },
    Page {
        fetch_url: "https://www.cdc.gov/water-emergency/about/index.html",
        source_url: "https://www.cdc.gov/water-emergency/about/index.html",
        slug: "cdc-make-water-safe-in-an-emergency",
        category: "Water",
        credit: "Centers for Disease Control and Prevention",
        roots: CDC_ROOTS,
    },
];
