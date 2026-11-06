//! Hybrid search with a mock embedding model: vector matches without shared words,
//! fallback to BM25, model and index checks, and user document vectors.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use anyhow::{Result, bail};
use prepstick_library::embed::{EmbedSpec, Embedder, normalize};
use prepstick_library::vectors::{self, Quant, VectorMeta};
use prepstick_library::{HybridConfig, Library, build};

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
    let index = out.join("index/library.sqlite");
    let vectors = out.join("index").join(vectors::FILE_NAME);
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
