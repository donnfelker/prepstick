//! Schema v3: originals kept in the pack, a page per passage, and pictures per passage.

use std::path::Path;

use prepstick_library::citations::CitationTracker;
use prepstick_library::{Library, build, schema, tools};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n0000fake png body";

fn write(dir: &Path, name: &str, text: &[u8]) {
    let p = dir.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn pack(root: &Path) -> std::path::PathBuf {
    let pack = root.join("src/mini");
    write(
        &pack,
        "pack.toml",
        b"id = \"mini\"\nname = \"Mini\"\ndate = \"2026-11-14\"\n",
    );
    let body = "Keep the canner lid on and vent steam for ten minutes before you add the weight. "
        .repeat(12);
    write(
        &pack,
        "guide.md",
        format!(
            "---\nid: usda-guide\ntitle: Canning Guide\nsource_url: https://nchfp.uga.edu/guide.pdf\nlicense: public-domain\noriginal: originals/guide.pdf\n---\n\n<!-- page 1 -->\n\n# Canning Guide\n\n{body}\n\n<!-- page 2 -->\n\n## Pressure canners\n\n{body}\n\n<!-- page 4 -->\n\n## Altitude\n\n{body}\n"
        )
        .as_bytes(),
    );
    write(&pack, "originals/guide.pdf", b"%PDF-1.4 fake");
    write(
        &pack,
        "water.md",
        b"---\nid: gov-water\ntitle: Water\nsource_url: https://www.ready.gov/water\nlicense: public-domain\n---\n\n# Water\n\nStore one gallon of water per person per day.\n\n![An illustration of water boiling on the stove.](images/abc123.png \"https://www.ready.gov/sites/default/files/boil.png\")\n\nBoil water for one full minute.\n",
    );
    write(&pack, "images/abc123.png", PNG);
    write(
        &pack,
        "unused.md",
        b"---\nid: gov-plain\ntitle: Plain\nsource_url: https://www.ready.gov/plain\nlicense: public-domain\n---\n\nNo pictures here.\n",
    );
    write(&pack, "images/not-used.png", PNG);
    pack
}

#[test]
fn pages_pictures_and_originals_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let src = pack(tmp.path());
    let out = tmp.path().join("stick/library");
    let report = build::build_library(&[src], &out).unwrap();

    // Only files articles use are copied into the pack folder on the stick.
    let dest = out.join("packs/mini-2026-11-14");
    assert!(dest.join("originals/guide.pdf").is_file());
    assert!(dest.join("images/abc123.png").is_file());
    assert!(!dest.join("images/not-used.png").exists());
    let lic = std::fs::read_to_string(out.join("LICENSES-mini.md")).unwrap();
    assert!(lic.contains("originals/guide.pdf"), "{lic}");
    assert!(
        lic.contains("https://www.ready.gov/sites/default/files/boil.png"),
        "{lic}"
    );

    let lib = Library::open(&report.index, &tmp.path().join("docs.sqlite")).unwrap();
    let g = lib.read_article("usda-guide").unwrap().unwrap();
    let o = g.original.clone().unwrap();
    assert_eq!(
        (o.pack.as_str(), o.path.as_str(), o.kind.as_str()),
        ("mini", "originals/guide.pdf", "pdf")
    );
    assert!(g.passages.len() >= 3, "{}", g.passages.len());
    assert_eq!(g.passages[0].page, Some(1));
    for p in &g.passages {
        assert!(!p.text.contains("<!--"), "{}", p.text);
        assert!(p.page.is_some());
    }
    let alt = g
        .passages
        .iter()
        .find(|p| p.text.contains("## Altitude"))
        .unwrap();
    assert_eq!(alt.page, Some(4));
    assert_eq!(lib.passage_page("usda-guide", alt.index).unwrap(), Some(4));
    assert_eq!(lib.passage_page("usda-guide", 999).unwrap(), None);

    let w = lib.read_article("gov-water").unwrap().unwrap();
    assert!(w.original.is_none());
    assert_eq!(w.passages.len(), 1);
    let p = &w.passages[0];
    assert!(!p.text.contains("!["), "{}", p.text);
    assert_eq!(p.page, None);
    assert_eq!(p.images.len(), 1);
    assert_eq!(p.images[0].path, "images/abc123.png");
    assert_eq!(
        p.images[0].alt,
        "An illustration of water boiling on the stove."
    );
    let paras: Vec<&str> = p.text.split("\n\n").collect();
    assert_eq!(
        paras[p.images[0].at as usize],
        "Boil water for one full minute."
    );
    // Search never sees the picture's file name.
    assert!(lib.search("abc123", 5).unwrap().is_empty());

    // A cited passage of a PDF article links to its original page.
    let mut t = CitationTracker::new();
    tools::execute(
        &lib,
        &mut t,
        "read_article",
        &format!(r#"{{"id": "usda-guide", "passage": {}}}"#, alt.index),
    );
    tools::execute(&lib, &mut t, "read_article", r#"{"id": "gov-water"}"#);
    let sources = t.build_sources(&lib).unwrap();
    let s = sources
        .iter()
        .find(|s| s.article_id == "usda-guide")
        .unwrap();
    assert_eq!(
        s.original_url.as_deref(),
        Some(format!("/library/original/usda-guide?p={}", alt.index).as_str())
    );
    let s = sources
        .iter()
        .find(|s| s.article_id == "gov-water")
        .unwrap();
    assert_eq!(s.original_url, None);
}

#[test]
fn missing_or_unsafe_files_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let src = pack(tmp.path());
    std::fs::remove_file(src.join("images/abc123.png")).unwrap();
    let err = build::build_library(std::slice::from_ref(&src), &tmp.path().join("out"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("water.md"), "{err}");

    write(&src, "images/abc123.png", PNG);
    write(
        &src,
        "bad.md",
        b"---\nid: gov-bad\ntitle: Bad\nsource_url: https://www.ready.gov/bad\nlicense: public-domain\noriginal: ../secret.pdf\n---\n\nText.\n",
    );
    assert!(build::build_library(std::slice::from_ref(&src), &tmp.path().join("out")).is_err());
    write(
        &src,
        "bad.md",
        b"---\nid: gov-bad\ntitle: Bad\nsource_url: https://www.ready.gov/bad\nlicense: public-domain\noriginal: originals/page.html\n---\n\nText.\n",
    );
    write(&src, "originals/page.html", b"<script>");
    assert!(build::build_library(&[src], &tmp.path().join("out")).is_err());
    assert!(!build::pack_file_ok("images/x.svg"));
    assert!(!build::pack_file_ok("images/.x.png"));
    assert!(!build::pack_file_ok("images/a/b.png"));
    assert!(build::pack_file_ok("images/a-b_1.jpeg"));
}

/// A schema v2 bundled index (built before originals) still opens and reads, with
/// no pages, pictures, or originals.
#[test]
fn version_2_index_still_reads() {
    let tmp = tempfile::tempdir().unwrap();
    let src = pack(tmp.path());
    let out = tmp.path().join("stick/library");
    let report = build::build_library(&[src], &out).unwrap();
    {
        let c = rusqlite::Connection::open(&report.index_files[0]).unwrap();
        c.execute_batch(
            "DROP TABLE passage_images;
             ALTER TABLE articles DROP COLUMN original;
             ALTER TABLE passages DROP COLUMN page;
             UPDATE meta SET value = '2' WHERE key = 'schema_version';",
        )
        .unwrap();
    }
    let lib = Library::open(&report.index, &tmp.path().join("docs.sqlite")).unwrap();
    let g = lib.read_article("usda-guide").unwrap().unwrap();
    assert!(g.original.is_none());
    assert!(
        g.passages
            .iter()
            .all(|p| p.page.is_none() && p.images.is_empty())
    );
    assert_eq!(lib.original("usda-guide").unwrap(), None);
    assert!(!lib.search("canner", 3).unwrap().is_empty());
}

#[test]
fn newer_index_is_refused_with_a_clear_message() {
    let tmp = tempfile::tempdir().unwrap();
    let src = pack(tmp.path());
    let report = build::build_library(&[src], &tmp.path().join("lib")).unwrap();
    {
        let c = rusqlite::Connection::open(&report.index_files[0]).unwrap();
        c.execute(
            "UPDATE meta SET value = '9' WHERE key = 'schema_version'",
            [],
        )
        .unwrap();
    }
    let err = match Library::open(&report.index, &tmp.path().join("docs.sqlite")) {
        Ok(_) => panic!("a version 9 index opened"),
        Err(e) => format!("{e:#}"),
    };
    assert!(err.contains("schema version 9"), "{err}");
    assert!(
        err.contains(&format!("versions 1 to {}", schema::SCHEMA_VERSION)),
        "{err}"
    );
}

/// A version 2 documents index gains the new column and table in place.
#[test]
fn version_2_documents_index_is_migrated() {
    let tmp = tempfile::tempdir().unwrap();
    let docs = tmp.path().join("documents.sqlite");
    {
        let c = rusqlite::Connection::open(&docs).unwrap();
        c.execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta VALUES ('schema_version', '2'), ('text_normalization', 'nfkc');
             CREATE TABLE articles (id TEXT PRIMARY KEY, pack TEXT, title TEXT NOT NULL,
                 source_url TEXT, license TEXT, credit TEXT, origin TEXT NOT NULL,
                 weight REAL NOT NULL DEFAULT 1.0, category TEXT NOT NULL DEFAULT 'Other',
                 letter TEXT NOT NULL DEFAULT '#');
             CREATE TABLE passages (pid INTEGER PRIMARY KEY, article_id TEXT NOT NULL,
                 idx INTEGER NOT NULL, text TEXT NOT NULL, UNIQUE (article_id, idx));
             INSERT INTO articles (id, title, origin) VALUES ('doc-1', 'notes', 'documents');
             INSERT INTO passages (article_id, idx, text) VALUES ('doc-1', 0, 'my notes');",
        )
        .unwrap();
    }
    let lib = Library::open(&tmp.path().join("none.sqlite"), &docs).unwrap();
    let a = lib.read_article("doc-1").unwrap().unwrap();
    assert_eq!(a.passages[0].text, "my notes");
    assert_eq!(a.passages[0].page, None);
    drop(lib);
    let c = rusqlite::Connection::open(&docs).unwrap();
    assert!(schema::has_original_columns(&c).unwrap());
    let v: String = c
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v, schema::SCHEMA_VERSION);
}
