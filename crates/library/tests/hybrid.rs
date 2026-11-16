//! Hybrid search with a mock embedding model: vector matches without shared words,
//! fallback to BM25, model and index checks, and user document vectors. Then the
//! per-pack index files: opening and merging them, passage ids that repeat across
//! files, the older single-file layout, a one-pack library ranking as before, the
//! split tool, and per-pack vector checks.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use anyhow::{Result, bail};
use prepstick_library::embed::{EmbedSpec, Embedder, normalize};
use prepstick_library::vectors::{self, Quant, VectorMeta};
use prepstick_library::{HitText, HybridConfig, Library, SearchHit, build, bundled, split};

/// Words that mean the same thing share a dimension, so texts with no words in
/// common can still be close. Everything else hashes into the last dimensions.
const CONCEPTS: &[&[&str]] = &[
    &[
        "poison",
        "poisoning",
        "swallowed",
        "ate",
        "sink",
        "cleaner",
        "chemicals",
    ],
    &[
        "water", "drink", "drinking", "tap", "faucet", "bleach", "purify",
    ],
    &["burn", "burned", "stove", "hot", "scald"],
    &["tornado", "sirens", "funnel", "shelter"],
];
const DIMS: usize = 8;

fn embed_text(text: &str) -> Vec<f32> {
    let mut v = vec![0.0f32; DIMS];
    for w in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        let w = w.to_lowercase();
        match CONCEPTS.iter().position(|c| c.contains(&w.as_str())) {
            Some(i) => v[i] += 1.0,
            None => {
                let h = w
                    .bytes()
                    .fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
                v[CONCEPTS.len() + (h as usize % (DIMS - CONCEPTS.len()))] += 0.2;
            }
        }
    }
    normalize(&mut v);
    v
}

#[derive(Default)]
struct MockEmbedder {
    fail: AtomicBool,
    calls: AtomicUsize,
}

impl Embedder for MockEmbedder {
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail.load(Ordering::SeqCst) {
            bail!("connection refused");
        }
        Ok(texts.iter().map(|t| embed_text(t)).collect())
    }
}

fn spec() -> EmbedSpec {
    EmbedSpec {
        model_id: "mock".into(),
        model_sha256: "cd".repeat(32),
        dims: DIMS,
        query_prefix: "query: ".into(),
        document_prefix: "passage: ".into(),
        max_tokens: 512,
    }
}

struct Fixture {
    dir: tempfile::TempDir,
    index: PathBuf,
    vectors: PathBuf,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("pack");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(
        p.join("pack.toml"),
        "id = \"t\"\nname = \"Test\"\ndate = \"2026-11-06\"\n",
    )
    .unwrap();
    let articles = [
        (
            "poison-help",
            "Poisoning",
            "Call Poison Control at once if a child swallowed household chemicals or cleaner.",
        ),
        (
            "water-treat",
            "Make water safe",
            "Add bleach to tap water and wait 30 minutes before you drink it.",
        ),
        (
            "burn-care",
            "Burns",
            "Cool a burn from a hot stove under cool running water for 20 minutes.",
        ),
        (
            "tornado-safe",
            "Tornado safety",
            "Go to a small interior room on the lowest floor when sirens sound.",
        ),
        (
            "garden",
            "Garden beans",
            "Plant snap beans after the last frost in well drained soil.",
        ),
    ];
    for (id, title, body) in articles {
        std::fs::write(
            p.join(format!("{id}.md")),
            format!("---\nid: {id}\ntitle: {title}\nsource_url: https://www.ready.gov/{id}\nlicense: public-domain\n---\n{body}\n"),
        )
        .unwrap();
    }
    let out = dir.path().join("out");
    build::build_library(&[p], &out).unwrap();
    let index = out.join("index/t.sqlite");
    let vectors = bundled::vectors_file_for(&index);
    assert_eq!(vectors, out.join("index/t.vectors.bin"));
    write_vectors(&index, &vectors, &spec());
    Fixture {
        dir,
        index,
        vectors,
    }
}

/// What `library-build embed` writes, with the mock model.
fn write_vectors(index: &Path, out: &Path, spec: &EmbedSpec) {
    let conn = rusqlite::Connection::open(index).unwrap();
    let built_at: String = conn
        .query_row("SELECT value FROM meta WHERE key = 'built_at'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT p.pid, a.title, p.text FROM passages p JOIN articles a ON a.id = p.article_id",
        )
        .unwrap();
    let recs: Vec<(u32, Vec<f32>)> = stmt
        .query_map([], |r| {
            let pid: i64 = r.get(0)?;
            let title: String = r.get(1)?;
            let text: String = r.get(2)?;
            Ok((pid as u32, embed_text(&spec.document_text(&title, &text))))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let meta = VectorMeta {
        format: vectors::FORMAT,
        model: spec.clone(),
        quant: Quant::Int8,
        count: 0,
        index_built_at: Some(built_at),
        index_passages: Some(recs.len() as u64),
        created_at: "2026-11-06T00:00:00Z".into(),
        build_seconds: None,
    };
    vectors::write(out, &meta, &recs).unwrap();
}

fn open(f: &Fixture) -> Library {
    Library::open(&f.index, &f.dir.path().join("data/documents.sqlite")).unwrap()
}

fn ids(lib: &Library, q: &str) -> Vec<String> {
    lib.search(q, 5)
        .unwrap()
        .into_iter()
        .map(|h| h.article_id)
        .collect()
}

#[test]
fn vectors_find_passages_that_share_no_words_with_the_query() {
    let f = fixture();
    let lib = open(&f);
    let q = "she grabbed the jug from the sink";
    // Keyword search: no article has these words.
    assert!(!ids(&lib, q).contains(&"poison-help".to_string()));

    lib.attach_vectors(&f.vectors).unwrap();
    let mock = Arc::new(MockEmbedder::default());
    lib.set_embedder(spec(), mock.clone()).unwrap();
    assert!(lib.hybrid_status().active);
    let hits = lib.search(q, 5).unwrap();
    assert_eq!(hits[0].article_id, "poison-help", "{hits:?}");
    // The hit is a real passage, so citations and jump-to-passage still work.
    let article = lib.read_article(&hits[0].article_id).unwrap().unwrap();
    assert!(article.passages.iter().any(|p| p.index == hits[0].passage));
    assert!(!hits[0].text.is_empty());

    // Keyword matches still rank: an exact-term query keeps its article first.
    assert_eq!(ids(&lib, "snap beans frost")[0], "garden");
    // search_library runs the same query twice; the second is served from the cache.
    let before = mock.calls.load(Ordering::SeqCst);
    prepstick_library::tools::search_hits(&lib, q, 5).unwrap();
    prepstick_library::tools::search_hits(&lib, q, 5).unwrap();
    assert_eq!(mock.calls.load(Ordering::SeqCst), before + 1);
}

#[test]
fn engine_errors_and_hybrid_off_fall_back_to_bm25() {
    let f = fixture();
    let plain = open(&f);
    let lib = open(&f);
    lib.attach_vectors(&f.vectors).unwrap();
    let mock = Arc::new(MockEmbedder::default());
    lib.set_embedder(spec(), mock.clone()).unwrap();
    let queries = [
        "boil water bleach",
        "my kid ate something from under the sink",
        "tornado",
    ];

    mock.fail.store(true, Ordering::SeqCst);
    for q in queries {
        assert_eq!(
            lib.search(q, 5).unwrap(),
            plain.search(q, 5).unwrap(),
            "{q}"
        );
    }
    mock.fail.store(false, Ordering::SeqCst);

    lib.set_hybrid_config(HybridConfig {
        enabled: false,
        ..HybridConfig::default()
    });
    assert!(!lib.hybrid_status().active);
    for q in queries {
        assert_eq!(
            lib.search(q, 5).unwrap(),
            plain.search(q, 5).unwrap(),
            "{q}"
        );
    }

    lib.set_hybrid_config(HybridConfig::default());
    lib.clear_embedder();
    for q in queries {
        assert_eq!(
            lib.search(q, 5).unwrap(),
            plain.search(q, 5).unwrap(),
            "{q}"
        );
    }
}

#[test]
fn mismatched_models_and_indexes_are_refused() {
    let f = fixture();
    let lib = open(&f);
    lib.attach_vectors(&f.vectors).unwrap();
    let other = EmbedSpec {
        model_sha256: "ee".repeat(32),
        ..spec()
    };
    let err = lib
        .set_embedder(other, Arc::new(MockEmbedder::default()))
        .unwrap_err();
    assert!(format!("{err:#}").contains("made with mock"), "{err:#}");
    assert!(!lib.hybrid_status().active);

    // Vectors from another build of the index point at the wrong passages.
    let stale = f.dir.path().join("stale.bin");
    let conn = rusqlite::Connection::open(&f.index).unwrap();
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM passages", [], |r| r.get(0))
        .unwrap();
    let meta = VectorMeta {
        format: vectors::FORMAT,
        model: spec(),
        quant: Quant::Int8,
        count: 0,
        index_built_at: Some("1999-01-01T00:00:00Z".into()),
        index_passages: Some(n as u64),
        created_at: "2026-11-06T00:00:00Z".into(),
        build_seconds: None,
    };
    vectors::write(&stale, &meta, &[(1, embed_text("water"))]).unwrap();
    let lib2 = open(&f);
    assert!(lib2.attach_vectors(&stale).is_err());
    assert!(
        lib2.attach_vectors(&f.dir.path().join("missing.bin"))
            .is_err()
    );
}

#[test]
fn documents_get_vectors_after_upload_and_lose_them_on_delete() {
    let f = fixture();
    let lib = open(&f);
    lib.attach_vectors(&f.vectors).unwrap();
    let docs = f.dir.path().join("data/documents");
    std::fs::create_dir_all(&docs).unwrap();
    let file = docs.join("family plan.txt");
    std::fs::write(&file, "Under the sink we keep the drain cleaner locked up.").unwrap();
    let info = lib.add_document(&file).unwrap();

    // No engine yet: nothing to do, keyword search still finds the document.
    assert_eq!(lib.embed_missing_documents().unwrap(), 0);
    lib.set_embedder(spec(), Arc::new(MockEmbedder::default()))
        .unwrap();
    assert_eq!(
        lib.embed_missing_documents().unwrap(),
        info.passage_count as usize
    );
    // Already embedded: nothing more.
    assert_eq!(lib.embed_missing_documents().unwrap(), 0);

    let rows = |path: &Path| -> i64 {
        rusqlite::Connection::open(path)
            .unwrap()
            .query_row("SELECT COUNT(*) FROM passage_vectors", [], |r| r.get(0))
            .unwrap()
    };
    let docs_db = f.dir.path().join("data/documents.sqlite");
    assert_eq!(rows(&docs_db), info.passage_count as i64);

    // "swallowed chemicals" shares no word with the document, only meaning.
    let hits = lib.search("swallowed chemicals", 5).unwrap();
    assert!(
        hits.iter()
            .any(|h| h.article_id == info.id && h.origin == "documents"),
        "{hits:?}"
    );

    lib.remove_document(&info.id).unwrap();
    assert_eq!(rows(&docs_db), 0);
    assert!(
        lib.search("swallowed chemicals", 5)
            .unwrap()
            .iter()
            .all(|h| h.article_id != info.id)
    );
}

// Per-pack index files.

/// Write a pack folder `<root>/<id>` with `(id, title, body)` articles.
fn pack(root: &Path, id: &str, articles: &[(&str, &str, &str)]) -> PathBuf {
    let p = root.join(id);
    std::fs::create_dir_all(&p).unwrap();
    let name = if id == "wikipedia-full" {
        "Full Wikipedia"
    } else {
        id
    };
    std::fs::write(
        p.join("pack.toml"),
        format!("id = \"{id}\"\nname = \"{name}\"\ndate = \"2026-11-15\"\n"),
    )
    .unwrap();
    for (aid, title, body) in articles {
        let url = if id == "wikipedia-full" {
            format!("https://en.wikipedia.org/wiki/{aid}")
        } else {
            format!("https://www.ready.gov/{aid}")
        };
        let lic = if id == "wikipedia-full" {
            "license: CC-BY-SA-4.0\ncredit: Wikipedia contributors"
        } else {
            "license: public-domain"
        };
        std::fs::write(
            p.join(format!("{aid}.md")),
            format!("---\nid: {aid}\ntitle: {title}\nsource_url: {url}\n{lic}\n---\n{body}\n"),
        )
        .unwrap();
    }
    p
}

/// Emergency pack, a second emergency pack, and a reference pack. Each pack's first
/// passage has id 1 in its own file.
fn three_packs(root: &Path) -> Vec<PathBuf> {
    vec![
        pack(
            root,
            "essentials",
            &[
                (
                    "e-water",
                    "Make water safe",
                    "Add bleach to tap water and wait 30 minutes before you drink it.",
                ),
                (
                    "e-tornado",
                    "Tornado safety",
                    "Go to a small interior room on the lowest floor when sirens sound.",
                ),
                (
                    "e-garden",
                    "Garden beans",
                    "Plant snap beans after the last frost in well drained soil.",
                ),
            ],
        ),
        pack(
            root,
            "medlineplus",
            &[
                (
                    "m-poison",
                    "Poisoning",
                    "Call Poison Control at once if a child swallowed household chemicals or cleaner.",
                ),
                (
                    "m-burn",
                    "Burns",
                    "Cool a burn from a hot stove under cool running water for 20 minutes.",
                ),
            ],
        ),
        pack(
            root,
            "wikipedia-full",
            &[
                (
                    "w-bleach",
                    "Bleach",
                    "Bleach is a chemical. Bleach in water. Bleach water bleach tap water.",
                ),
                (
                    "w-beans",
                    "Bean",
                    "A bean is the seed of a plant. Snap beans, frost, soil, and beans.",
                ),
            ],
        ),
    ]
}

/// Vectors for every per-pack file in `dir` (what `library-build embed` writes).
fn embed_dir(dir: &Path) {
    for f in bundled::pack_index_files(dir).unwrap() {
        write_vectors(&f, &bundled::vectors_file_for(&f), &spec());
    }
}

fn open_at(index: &Path, docs: &Path) -> Library {
    Library::open(index, &docs.join("documents.sqlite")).unwrap()
}

fn hybrid_on(lib: &Library, index: &Path) {
    lib.attach_vectors(index).unwrap();
    lib.set_embedder(spec(), Arc::new(MockEmbedder::default()))
        .unwrap();
}

const QUERIES: &[&str] = &[
    "bleach tap water",
    "my kid swallowed cleaner from under the sink",
    "snap beans frost",
    "hot stove burn",
    "tornado sirens",
    "the",
];

fn all_hits(lib: &Library) -> Vec<Vec<SearchHit>> {
    QUERIES
        .iter()
        .map(|q| lib.search_with(q, 5, HitText::Full).unwrap())
        .collect()
}

#[test]
fn per_pack_files_open_and_search_as_one_library() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("lib");
    build::build_library(&three_packs(tmp.path()), &out).unwrap();
    let dir = out.join("index");
    let names: Vec<String> = bundled::pack_index_files(&dir)
        .unwrap()
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        [
            "essentials.sqlite",
            "medlineplus.sqlite",
            "wikipedia-full.sqlite"
        ]
    );
    let lib = open_at(&dir, tmp.path());
    // Reference packs are searched last.
    assert!(lib.index_files()[2].ends_with("wikipedia-full.sqlite"));
    let packs: Vec<String> = lib.packs().unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(packs, ["wikipedia-full", "essentials", "medlineplus"]);
    // Each file has one pack, with passage ids from 1.
    for f in lib.index_files() {
        let c = rusqlite::Connection::open(&f).unwrap();
        let (n, min): (i64, i64) = c
            .query_row(
                "SELECT (SELECT COUNT(*) FROM packs), (SELECT MIN(pid) FROM passages)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((n, min), (1, 1), "{}", f.display());
    }
    // Hits from every pack, read back from the right file.
    let hits = lib.search("bleach tap water poison burn", 10).unwrap();
    for pack in ["essentials", "medlineplus", "wikipedia-full"] {
        assert!(
            hits.iter().any(|h| h.pack.as_deref() == Some(pack)),
            "{pack}: {hits:?}"
        );
    }
    let art = lib.read_article("m-burn").unwrap().unwrap();
    assert_eq!(art.pack.as_deref(), Some("medlineplus"));
    assert!(art.passages[0].text.contains("hot stove"));
    assert_eq!(
        lib.article_info("w-beans")
            .unwrap()
            .unwrap()
            .pack
            .as_deref(),
        Some("wikipedia-full")
    );
    assert!(lib.read_article("nope").unwrap().is_none());
    // Emergency passages rank above the reference pack's on the same words.
    assert_eq!(
        lib.search("bleach tap water", 5).unwrap()[0].article_id,
        "e-water"
    );
    // Browse across files.
    assert_eq!(lib.categories(None).unwrap().len(), 3);
    let page = lib
        .list_articles(&prepstick_library::ArticleQuery::default())
        .unwrap();
    assert_eq!(page.total, 7);
    let titles: Vec<&str> = page.articles.iter().map(|a| a.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Bean",
            "Bleach",
            "Burns",
            "Garden beans",
            "Make water safe",
            "Poisoning",
            "Tornado safety"
        ]
    );
    let second = lib
        .list_articles(&prepstick_library::ArticleQuery {
            offset: 2,
            limit: 2,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        second
            .articles
            .iter()
            .map(|a| a.title.as_str())
            .collect::<Vec<_>>(),
        ["Burns", "Garden beans"]
    );
    let letters = lib.letter_counts(None, None).unwrap();
    assert_eq!(letters.get("B"), Some(&3));
    // Word counts add up every file.
    let (total, counts) = lib.word_frequencies(&["bleach".into()]).unwrap();
    assert_eq!(total, 7);
    assert_eq!(counts, [2]);
}

#[test]
fn passage_ids_repeat_across_files_and_resolve_to_their_own_pack() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("lib");
    build::build_library(&three_packs(tmp.path()), &out).unwrap();
    let dir = out.join("index");
    embed_dir(&dir);
    let lib = open_at(&dir, tmp.path());
    let attached = lib.attach_vectors(&dir).unwrap();
    assert_eq!(attached.files.len(), 3);
    assert_eq!(attached.count, 7);
    lib.set_embedder(spec(), Arc::new(MockEmbedder::default()))
        .unwrap();
    // No keyword in common: only the vectors find it. Passage id 1 is also
    // essentials' "Make water safe" and Wikipedia's "Bleach".
    let hits = lib
        .search("she ate something from under the sink", 5)
        .unwrap();
    assert_eq!(hits[0].article_id, "m-poison", "{hits:?}");
    assert_eq!(hits[0].pack.as_deref(), Some("medlineplus"));
    let full = lib
        .search_with("she ate something from under the sink", 5, HitText::Full)
        .unwrap();
    assert!(full[0].text.contains("Poison Control"), "{full:?}");
    // Every hit is unique by article and passage and reads back from its own file.
    let hits = lib.search("water bleach poison burn tornado", 10).unwrap();
    let mut seen = std::collections::HashSet::new();
    for h in &hits {
        assert!(seen.insert((h.article_id.clone(), h.passage)), "{hits:?}");
        let art = lib.read_article(&h.article_id).unwrap().unwrap();
        assert_eq!(art.pack, h.pack);
        assert!(art.passages.iter().any(|p| p.index == h.passage));
    }
}

#[test]
fn older_single_file_layout_is_still_read() {
    let tmp = tempfile::tempdir().unwrap();
    let srcs = three_packs(tmp.path());
    let per_pack = tmp.path().join("new/index");
    build::build_library(&srcs, &tmp.path().join("new")).unwrap();
    let legacy = tmp.path().join("old/index");
    std::fs::create_dir_all(&legacy).unwrap();
    let packs: Vec<_> = srcs.iter().map(|d| build::load_pack(d).unwrap()).collect();
    let file = legacy.join(bundled::LEGACY_INDEX);
    build::write_index(&packs, &file).unwrap();
    write_vectors(&file, &legacy.join(bundled::LEGACY_VECTORS), &spec());

    let old = open_at(&legacy, &tmp.path().join("d1"));
    assert_eq!(old.index_files(), vec![file.clone()]);
    assert_eq!(old.packs().unwrap().len(), 3);
    assert_eq!(old.attach_vectors(&legacy).unwrap().count, 7);
    // The file alone opens the same way.
    let alone = open_at(&file, &tmp.path().join("d2"));
    assert_eq!(alone.packs().unwrap(), old.packs().unwrap());
    old.set_embedder(spec(), Arc::new(MockEmbedder::default()))
        .unwrap();
    let hits = old
        .search("she ate something from under the sink", 5)
        .unwrap();
    assert_eq!(hits[0].article_id, "m-poison");
    assert_eq!(
        old.search("bleach tap water", 5).unwrap()[0].article_id,
        "e-water"
    );
    assert!(old.read_article("w-beans").unwrap().is_some());

    // With both layouts in one folder, the per-pack files are used.
    for f in bundled::pack_index_files(&per_pack).unwrap() {
        std::fs::copy(&f, legacy.join(f.file_name().unwrap())).unwrap();
    }
    let both = open_at(&legacy, &tmp.path().join("d3"));
    assert_eq!(both.index_files().len(), 3);
    assert!(both.index_files().iter().all(|f| f != &file));
}

#[test]
fn one_pack_ranks_as_in_a_single_file() {
    // The default stick image has Essentials only: its per-pack file must search
    // exactly as an older single index of that one pack.
    let tmp = tempfile::tempdir().unwrap();
    let srcs = three_packs(tmp.path());
    let essentials = &srcs[..1];
    build::build_library(essentials, &tmp.path().join("new")).unwrap();
    let new_dir = tmp.path().join("new/index");
    embed_dir(&new_dir);
    let old_dir = tmp.path().join("old/index");
    std::fs::create_dir_all(&old_dir).unwrap();
    let file = old_dir.join(bundled::LEGACY_INDEX);
    build::write_index(&[build::load_pack(&srcs[0]).unwrap()], &file).unwrap();
    write_vectors(&file, &old_dir.join(bundled::LEGACY_VECTORS), &spec());

    let new = open_at(&new_dir, &tmp.path().join("d1"));
    let old = open_at(&old_dir, &tmp.path().join("d2"));
    let strip = |v: Vec<Vec<SearchHit>>| v; // scores included: exact match
    assert_eq!(strip(all_hits(&new)), strip(all_hits(&old)));
    for cfg in [
        HybridConfig::default(),
        HybridConfig {
            bm25_idf_scale: !HybridConfig::default().bm25_idf_scale,
            ..HybridConfig::default()
        },
    ] {
        new.set_hybrid_config(cfg);
        old.set_hybrid_config(cfg);
        assert_eq!(all_hits(&new), all_hits(&old));
    }
    hybrid_on(&new, &new_dir);
    hybrid_on(&old, &old_dir);
    assert_eq!(all_hits(&new), all_hits(&old));
}

#[test]
fn split_tool_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let srcs = three_packs(tmp.path());
    // An older single index of every pack, with vectors.
    let old_dir = tmp.path().join("old/index");
    std::fs::create_dir_all(&old_dir).unwrap();
    let packs: Vec<_> = srcs.iter().map(|d| build::load_pack(d).unwrap()).collect();
    let old_file = old_dir.join(bundled::LEGACY_INDEX);
    build::write_index(&packs, &old_file).unwrap();
    let old_vectors = old_dir.join(bundled::LEGACY_VECTORS);
    write_vectors(&old_file, &old_vectors, &spec());

    let split_dir = tmp.path().join("split/index");
    let done = split::split_index(&old_file, Some(&old_vectors), &split_dir, &[]).unwrap();
    assert_eq!(
        done.iter()
            .map(|p| (p.pack.as_str(), p.articles, p.passages))
            .collect::<Vec<_>>(),
        [
            ("essentials", 3, 3),
            ("medlineplus", 2, 2),
            ("wikipedia-full", 2, 2)
        ]
    );
    assert!(
        done.iter()
            .all(|p| p.vectors.as_ref().is_some_and(|(_, n)| *n == p.passages))
    );
    let leftovers: Vec<_> = std::fs::read_dir(&split_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp") || n.ends_with(".partial"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    // Each split file holds what a build of that pack alone holds.
    let built = tmp.path().join("built");
    build::build_library(&srcs, &built).unwrap();
    let rows = |f: &Path| -> Vec<(i64, String, i64, String)> {
        let c = rusqlite::Connection::open(f).unwrap();
        let mut s = c
            .prepare("SELECT pid, article_id, idx, text FROM passages ORDER BY pid")
            .unwrap();
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    for p in &done {
        let b = bundled::pack_index_file(&built.join("index"), &p.pack);
        assert_eq!(rows(&p.index), rows(&b), "{}", p.pack);
    }

    // Searches give the same hits as the built per-pack files.
    let split_lib = open_at(&split_dir, &tmp.path().join("d1"));
    let built_lib = open_at(&built.join("index"), &tmp.path().join("d2"));
    let ids = |hits: Vec<Vec<SearchHit>>| -> Vec<Vec<(String, u32, String)>> {
        hits.into_iter()
            .map(|v| {
                v.into_iter()
                    .map(|h| (h.article_id, h.passage, format!("{:.9}", h.score)))
                    .collect()
            })
            .collect()
    };
    assert_eq!(ids(all_hits(&split_lib)), ids(all_hits(&built_lib)));

    // The vectors were remapped to the new ids and carry the new files' identity.
    embed_dir(&built.join("index"));
    hybrid_on(&split_lib, &split_dir);
    hybrid_on(&built_lib, &built.join("index"));
    assert_eq!(ids(all_hits(&split_lib)), ids(all_hits(&built_lib)));
    let old = vectors::VectorIndex::open(&old_vectors).unwrap();
    let med = vectors::VectorIndex::open(&split_dir.join("medlineplus.vectors.bin")).unwrap();
    // Medlineplus passages were ids 4 and 5 in the old file and are 1 and 2 now.
    assert_eq!(med.raw_record(1), old.raw_record(4));
    assert_eq!(med.raw_record(2), old.raw_record(5));
    assert_eq!(med.raw_record(3), None);

    // Only some packs, and refusals.
    let only = tmp.path().join("only");
    let done = split::split_index(&old_file, None, &only, &["medlineplus".into()]).unwrap();
    assert_eq!(done.len(), 1);
    assert!(done[0].vectors.is_none());
    assert!(split::split_index(&old_file, None, &only, &["nope".into()]).is_err());
    let stale = tmp.path().join("stale.bin");
    write_vectors(&split_dir.join("essentials.sqlite"), &stale, &spec());
    assert!(split::split_index(&old_file, Some(&stale), &only, &[]).is_err());
}

#[test]
fn per_pack_vectors_are_refused_when_their_index_differs() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("lib");
    build::build_library(&three_packs(tmp.path()), &out).unwrap();
    let dir = out.join("index");
    embed_dir(&dir);
    // Medlineplus gets essentials' vectors: same model, wrong index.
    std::fs::copy(
        dir.join("essentials.vectors.bin"),
        dir.join("medlineplus.vectors.bin"),
    )
    .unwrap();
    let lib = open_at(&dir, tmp.path());
    let a = lib.attach_vectors(&dir).unwrap();
    assert_eq!(a.files.len(), 2);
    assert!(
        a.files
            .iter()
            .all(|f| !f.ends_with("medlineplus.vectors.bin"))
    );
    assert_eq!(lib.hybrid_status().library_vector_count, 5);
    // A vector file named directly goes with the index file it was built from.
    let med = dir.join("medlineplus.sqlite");
    write_vectors(&med, &bundled::vectors_file_for(&med), &spec());
    lib.attach_vectors(&bundled::vectors_file_for(&med))
        .unwrap();
    assert_eq!(lib.hybrid_status().library_vector_count, 7);

    // Another model in one file: refused, the others kept.
    let other = EmbedSpec {
        model_sha256: "ee".repeat(32),
        ..spec()
    };
    let wiki = dir.join("wikipedia-full.sqlite");
    write_vectors(&wiki, &bundled::vectors_file_for(&wiki), &other);
    let lib = open_at(&dir, &tmp.path().join("d2"));
    let a = lib.attach_vectors(&dir).unwrap();
    assert!(
        a.files
            .iter()
            .all(|f| !f.ends_with("wikipedia-full.vectors.bin"))
    );

    // Nothing usable: an error.
    let lone = tmp.path().join("lone");
    std::fs::create_dir_all(&lone).unwrap();
    std::fs::copy(
        dir.join("medlineplus.sqlite"),
        lone.join("medlineplus.sqlite"),
    )
    .unwrap();
    std::fs::copy(
        dir.join("essentials.vectors.bin"),
        lone.join("medlineplus.vectors.bin"),
    )
    .unwrap();
    let lib = open_at(&lone, &tmp.path().join("d3"));
    let err = lib.attach_vectors(&lone).unwrap_err();
    assert!(
        format!("{err:#}").contains("another library index"),
        "{err:#}"
    );
    std::fs::remove_file(lone.join("medlineplus.vectors.bin")).unwrap();
    assert!(lib.attach_vectors(&lone).is_err());
}

#[test]
fn article_ids_must_be_unique_across_pack_files() {
    let tmp = tempfile::tempdir().unwrap();
    let srcs = three_packs(tmp.path());
    let out = tmp.path().join("lib");
    build::build_library(&srcs[..1], &out).unwrap();
    // A later pack reusing an essentials article id is refused...
    let dup = pack(
        tmp.path(),
        "extra",
        &[("e-water", "Water again", "More water.")],
    );
    let err = build::build_library(&[dup], &out).unwrap_err();
    assert!(format!("{err:#}").contains("e-water"), "{err:#}");
    assert!(!out.join("index/extra.sqlite").exists());
    // ...but rebuilding essentials itself replaces its own file.
    build::build_library(&srcs[..1], &out).unwrap();
    // Packs built one at a time open together.
    build::build_library(&srcs[1..2], &out).unwrap();
    let lib = open_at(&out.join("index"), tmp.path());
    assert_eq!(lib.packs().unwrap().len(), 2);
}

#[test]
fn legacy_file_with_a_reference_pack_ranks_it_below() {
    let tmp = tempfile::tempdir().unwrap();
    let srcs = three_packs(tmp.path());
    let dir = tmp.path().join("old/index");
    std::fs::create_dir_all(&dir).unwrap();
    let packs: Vec<_> = srcs.iter().map(|d| build::load_pack(d).unwrap()).collect();
    build::write_index(&packs, &dir.join(bundled::LEGACY_INDEX)).unwrap();
    let lib = open_at(&dir, tmp.path());
    let hits = lib.search("bleach tap water", 5).unwrap();
    assert_eq!(hits[0].article_id, "e-water", "{hits:?}");
    assert!(hits.iter().any(|h| h.article_id == "w-bleach"));
}
