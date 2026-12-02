//! End-to-end tests: build an index from a tiny inline pack in a temp dir, then
//! exercise search, read, documents, tools, and citations.

use std::path::{Path, PathBuf};

use prepstick_library::build;
use prepstick_library::citations::{CitationTracker, strip_model_sources};
use prepstick_library::tools;
use prepstick_library::{HitText, Library};
use tempfile::TempDir;

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

/// A pack with two official articles, one encyclopedia article, and one long article.
fn make_pack(root: &Path) -> PathBuf {
    let pack = root.join("src/mini");
    std::fs::create_dir_all(&pack).unwrap();
    write(
        &pack,
        "pack.toml",
        "id = \"mini\"\nname = \"Mini\"\ndate = \"2026-11-01\"\n",
    );
    write(
        &pack,
        "water.md",
        "---\nid: gov-water\ntitle: Emergency Water\nsource_url: https://www.ready.gov/water\nlicense: public-domain\n---\n\n# Emergency Water\n\nStore one gallon of water per person per day. Boil water for one full minute to make it safe.\n",
    );
    write(
        &pack,
        "co.md",
        "---\nid: medline-co\ntitle: Carbon Monoxide Poisoning\nsource_url: https://medlineplus.gov/carbonmonoxidepoisoning.html\nlicense: public-domain\ncredit: Courtesy of MedlinePlus from the National Library of Medicine\n---\n\nCarbon monoxide is a gas with no odor or color. Generators must run outdoors.\n",
    );
    write(
        &pack,
        "wiki.md",
        "---\nid: wiki-water\ntitle: Water (encyclopedia)\nsource_url: https://en.wikipedia.org/wiki/Water\nlicense: CC-BY-SA-4.0\ncredit: Wikipedia contributors\n---\n\nWater is a chemical compound. People boil water for one full minute to make it safe.\n",
    );
    let long: String = (0..40)
        .map(|i| format!("## Section {i}\n\nThis is section {i} about shelter building and tarp knots. {}\n\n", "More shelter words here. ".repeat(40)))
        .collect();
    write(
        &pack,
        "long.md",
        &format!(
            "---\nid: gov-shelter\ntitle: Shelter Guide\nsource_url: https://www.fema.gov/shelter\nlicense: public-domain\n---\n\n{long}"
        ),
    );
    pack
}

struct Env {
    _tmp: TempDir,
    lib: Library,
    docs_dir: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let pack = make_pack(tmp.path());
    let out = tmp.path().join("stick/library");
    let report = build::build_library(&[pack], &out).unwrap();
    assert_eq!(report.packs[0].1, 4);
    let docs_dir = tmp.path().join("stick/data/documents");
    std::fs::create_dir_all(&docs_dir).unwrap();
    let lib = Library::open(
        &report.index,
        &tmp.path().join("stick/data/documents.sqlite"),
    )
    .unwrap();
    Env {
        _tmp: tmp,
        lib,
        docs_dir,
    }
}

#[test]
fn build_writes_index_packs_and_licenses() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = make_pack(tmp.path());
    let out = tmp.path().join("lib");
    build::build_library(&[pack], &out).unwrap();
    assert!(out.join("index/mini.sqlite").is_file());
    assert!(!out.join("index/mini.sqlite.tmp").exists());
    assert!(!out.join("index/library.sqlite").exists());
    assert!(out.join("packs/mini-2026-11-01/water.md").is_file());
    assert!(out.join("packs/mini-2026-11-01/pack.toml").is_file());
    // `mini` is not the essentials pack, so its credits are in its own file, which
    // travels with it as an add-on; LICENSES.md does not name it.
    let lic = std::fs::read_to_string(out.join("LICENSES.md")).unwrap();
    assert!(!lic.contains("Emergency Water"), "{lic}");
    assert!(!lic.contains("mini"), "{lic}");
    let own = std::fs::read_to_string(out.join("LICENSES-mini.md")).unwrap();
    assert!(own.starts_with("# Library licenses: Mini (mini, 2026-11-01)"));
    assert!(own.contains("| Emergency Water | public-domain |  | https://www.ready.gov/water |"));
    assert!(own.contains("Courtesy of MedlinePlus from the National Library of Medicine"));
    assert!(own.contains("Attribution-ShareAlike"));
    assert!(own.contains("| Water (encyclopedia) | CC-BY-SA-4.0 | Wikipedia contributors |"));
    assert!(!own.contains("too many to show"));
    // Rebuilding over an existing output works.
    build::build_library(&[tmp.path().join("src/mini")], &out).unwrap();
}

#[test]
fn essentials_credits_stay_in_licenses_md() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = make_pack(tmp.path());
    std::fs::write(
        pack.join("pack.toml"),
        "id = \"essentials\"\nname = \"Essentials\"\ndate = \"2026-11-01\"\n",
    )
    .unwrap();
    let out = tmp.path().join("lib");
    build::build_library(&[pack], &out).unwrap();
    let lic = std::fs::read_to_string(out.join("LICENSES.md")).unwrap();
    assert!(lic.contains("## Pack: Essentials (essentials, 2026-11-01)"));
    assert!(lic.contains("| Emergency Water | public-domain |  | https://www.ready.gov/water |"));
    assert!(lic.contains("Attribution-ShareAlike"));
    assert!(!out.join("LICENSES-essentials.md").exists());
}

#[test]
fn build_without_article_copies_and_with_a_separate_license_list() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = make_pack(tmp.path());
    let out = tmp.path().join("lib");
    let opts = build::BuildOptions {
        copy_articles: false,
        license_list_inline_max: 2,
    };
    let report = build::build_library_with(std::slice::from_ref(&pack), &out, &opts).unwrap();
    assert_eq!(report.packs[0].1, 4);
    // Same index as a normal build: bodies are read back from the source files.
    let full = build::build_library(&[pack], &tmp.path().join("full")).unwrap();
    let count = |p: &std::path::Path| {
        let c = rusqlite::Connection::open(p).unwrap();
        c.query_row(
            "SELECT COUNT(*), SUM(LENGTH(text)) FROM passages",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .unwrap()
    };
    assert_eq!(count(&report.index_files[0]), count(&full.index_files[0]));
    let stored: String = rusqlite::Connection::open(&report.index_files[0])
        .unwrap()
        .query_row(
            "SELECT value FROM meta WHERE key = 'passage_count'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, count(&report.index_files[0]).0.to_string());
    assert!(out.join("packs/mini-2026-11-01/pack.toml").is_file());
    assert!(!out.join("packs/mini-2026-11-01/water.md").exists());
    // An add-on pack over the limit says so above its list, which the About page cuts.
    let lic = std::fs::read_to_string(out.join("LICENSES.md")).unwrap();
    assert!(!lic.contains("| Emergency Water |"));
    let list = std::fs::read_to_string(out.join("LICENSES-mini.md")).unwrap();
    let (head, table) = list.split_once(build::ARTICLE_TABLE_HEADER).unwrap();
    assert!(head.contains("Attribution-ShareAlike"), "{head}");
    assert!(
        head.contains("This pack has 4 articles, too many to show"),
        "{head}"
    );
    assert!(table.contains("| Emergency Water | public-domain |  | https://www.ready.gov/water |"));
    // A later build without the pack removes its list.
    std::fs::write(
        tmp.path().join("src/mini/pack.toml"),
        "id = \"essentials\"\nname = \"Essentials\"\ndate = \"2026-11-01\"\n",
    )
    .unwrap();
    let out = tmp.path().join("lib2");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("LICENSES-mini.md"), "left over").unwrap();
    let opts = build::BuildOptions {
        copy_articles: true,
        license_list_inline_max: 2,
    };
    build::build_library_with(&[tmp.path().join("src/mini")], &out, &opts).unwrap();
    assert!(!out.join("LICENSES-mini.md").exists());
    // The essentials pack over the limit points to its own list from LICENSES.md.
    let lic = std::fs::read_to_string(out.join("LICENSES.md")).unwrap();
    assert!(lic.contains("Attribution-ShareAlike"));
    assert!(lic.contains("LICENSES-essentials.md"), "{lic}");
    assert!(!lic.contains("| Emergency Water |"));
    let list = std::fs::read_to_string(out.join("LICENSES-essentials.md")).unwrap();
    assert!(list.contains("| Emergency Water | public-domain |  | https://www.ready.gov/water |"));
}

#[test]
fn build_refuses_excluded_sources() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = make_pack(tmp.path());
    write(
        &pack,
        "bad.md",
        "---\nid: howto\ntitle: How to\nsource_url: https://www.wikihow.com/Purify-Water\nlicense: CC-BY-NC-SA-3.0\ncredit: wikiHow\n---\n\nText.\n",
    );
    let err = build::build_library(&[pack], &tmp.path().join("out")).unwrap_err();
    assert!(format!("{err:#}").contains("excluded"), "{err:#}");
    assert!(!tmp.path().join("out/index/mini.sqlite").exists());
}

#[test]
fn missing_bundled_index_means_zero_packs() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::open(
        &tmp.path().join("nope/library.sqlite"),
        &tmp.path().join("d/docs.sqlite"),
    )
    .unwrap();
    assert!(lib.packs().unwrap().is_empty());
    assert!(lib.search("water", 5).unwrap().is_empty());
    assert_eq!(lib.read_article("gov-water").unwrap(), None);
    let prompt = tools::system_prompt(&lib).unwrap();
    assert!(prompt.contains("No library packs are installed."));
}

#[test]
fn bundled_index_is_not_written() {
    let e = env();
    let _ = e.lib.search("water", 3).unwrap();
    let index_dir = e._tmp.path().join("stick/library/index");
    let names: Vec<_> = std::fs::read_dir(index_dir)
        .unwrap()
        .map(|d| d.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["mini.sqlite"]);
}

#[test]
fn packs_are_listed() {
    let e = env();
    let packs = e.lib.packs().unwrap();
    assert_eq!(packs.len(), 1);
    assert_eq!(packs[0].id, "mini");
    assert_eq!(packs[0].article_count, 4);
    assert_eq!(packs[0].date, "2026-11-01");
}

#[test]
fn search_ranks_and_weights_official_sources() {
    let e = env();
    let hits = e.lib.search("boil water one full minute", 10).unwrap();
    assert!(hits.len() >= 2);
    let gov = hits
        .iter()
        .position(|h| h.article_id == "gov-water")
        .unwrap();
    let wiki = hits
        .iter()
        .position(|h| h.article_id == "wiki-water")
        .unwrap();
    assert!(
        gov < wiki,
        "official source should rank above encyclopedia: {hits:#?}"
    );
    assert!(hits.windows(2).all(|w| w[0].score >= w[1].score));
    assert_eq!(hits[0].origin, "library");
    assert_eq!(hits[0].pack.as_deref(), Some("mini"));
}

#[test]
fn search_uses_stemming_and_prefixes() {
    let e = env();
    let hits = e.lib.search("generator", 5).unwrap();
    assert_eq!(hits[0].article_id, "medline-co");
    // "boiling" stems to "boil".
    assert!(
        e.lib
            .search("boiling", 5)
            .unwrap()
            .iter()
            .any(|h| h.article_id == "gov-water")
    );
    // Prefix: "monox" finds "monoxide".
    assert!(
        e.lib
            .search("monox", 5)
            .unwrap()
            .iter()
            .any(|h| h.article_id == "medline-co")
    );
}

#[test]
fn bad_queries_never_error() {
    let e = env();
    for q in [
        "",
        "\"",
        "AND OR NOT",
        "title:water",
        "NEAR(",
        "*",
        "(((",
        "'; DROP TABLE articles; --",
        "💧💧",
        "the of and",
    ] {
        let r = e.lib.search(q, 5);
        assert!(r.is_ok(), "{q}: {r:?}");
    }
    assert!(e.lib.search("water", 0).unwrap().is_empty());
}

#[test]
fn snippets_and_full_text() {
    let e = env();
    let snip = e.lib.search("shelter tarp knots", 1).unwrap();
    let full = e
        .lib
        .search_with("shelter tarp knots", 1, HitText::Full)
        .unwrap();
    assert!(snip[0].text.chars().count() < full[0].text.chars().count());
    assert!(full[0].text.contains("tarp knots"));
}

#[test]
fn read_article_returns_all_passages() {
    let e = env();
    let a = e.lib.read_article("gov-shelter").unwrap().unwrap();
    assert!(a.passages.len() > 5);
    for (i, p) in a.passages.iter().enumerate() {
        assert_eq!(p.index as usize, i);
        assert!(p.text.chars().count() <= 1500);
        assert!(
            p.text.starts_with("## Section"),
            "heading should start each passage here"
        );
    }
    assert_eq!(
        a.source_url.as_deref(),
        Some("https://www.fema.gov/shelter")
    );
    assert_eq!(a.license.as_deref(), Some("public-domain"));
    let m = e.lib.read_article("medline-co").unwrap().unwrap();
    assert!(m.credit.unwrap().contains("MedlinePlus"));
    assert_eq!(e.lib.read_article("missing").unwrap(), None);
    assert_eq!(e.lib.read_article("doc-000000000000").unwrap(), None);
}

#[test]
fn documents_add_search_list_remove() {
    let e = env();
    let p = e.docs_dir.join("Family Plan.md");
    std::fs::write(
        &p,
        "# Family plan\n\nMeet at the blue mailbox on Elm Street.\n",
    )
    .unwrap();
    let info = e.lib.add_document(&p).unwrap();
    assert!(info.id.starts_with("doc-"));
    assert_eq!(info.file_name, "Family Plan.md");
    assert_eq!(info.passage_count, 1);
    assert!(chrono::DateTime::parse_from_rfc3339(&info.added_at).is_ok());

    let hits = e.lib.search("blue mailbox", 5).unwrap();
    assert_eq!(hits[0].article_id, info.id);
    assert_eq!(hits[0].origin, "documents");
    assert_eq!(hits[0].pack, None);

    let a = e.lib.read_article(&info.id).unwrap().unwrap();
    assert_eq!(a.title, "Family Plan");
    assert_eq!(a.source_url, None);

    // Re-adding replaces rather than duplicates.
    std::fs::write(&p, "# Family plan\n\nMeet at the red door.\n").unwrap();
    let again = e.lib.add_document(&p).unwrap();
    assert_eq!(again.id, info.id);
    assert_eq!(e.lib.list_documents().unwrap().len(), 1);
    assert!(e.lib.search("mailbox", 5).unwrap().is_empty());
    assert_eq!(e.lib.search("red door", 5).unwrap()[0].article_id, info.id);

    e.lib.remove_document(&info.id).unwrap();
    e.lib.remove_document(&info.id).unwrap(); // idempotent
    assert!(e.lib.list_documents().unwrap().is_empty());
    assert!(e.lib.search("red door", 5).unwrap().is_empty());
    assert_eq!(e.lib.read_article(&info.id).unwrap(), None);
}

#[test]
fn documents_reject_bad_files_clearly() {
    let e = env();
    let pdf = e.docs_dir.join("scan.pdf");
    std::fs::write(&pdf, b"%PDF-1.7 garbage").unwrap();
    let err = e.lib.add_document(&pdf).unwrap_err().to_string();
    assert!(err.contains("scan.pdf"), "{err}");
    let docx = e.docs_dir.join("a.docx");
    std::fs::write(&docx, b"x").unwrap();
    assert!(
        e.lib
            .add_document(&docx)
            .unwrap_err()
            .to_string()
            .contains("not a supported")
    );
}

#[test]
fn sync_documents_adds_updates_and_drops() {
    let e = env();
    std::fs::write(e.docs_dir.join("a.txt"), "Alpha notes about radios.").unwrap();
    std::fs::write(e.docs_dir.join("b.md"), "Bravo notes about maps.").unwrap();
    std::fs::write(e.docs_dir.join("._a.txt"), "mac junk").unwrap();
    std::fs::write(e.docs_dir.join("bad.pdf"), "not a pdf").unwrap();
    let r = e.lib.sync_documents_report(&e.docs_dir).unwrap();
    assert_eq!(r.added, vec!["a.txt", "b.md"]);
    assert_eq!(r.failed.len(), 1);
    assert_eq!(r.failed[0].0, "bad.pdf");

    // Nothing changed: nothing re-indexed.
    let r = e.lib.sync_documents_report(&e.docs_dir).unwrap();
    assert!(r.added.is_empty() && r.updated.is_empty() && r.removed.is_empty());

    // Change one (size differs), delete the other.
    std::fs::write(
        e.docs_dir.join("a.txt"),
        "Alpha notes about hand crank radios.",
    )
    .unwrap();
    std::fs::remove_file(e.docs_dir.join("b.md")).unwrap();
    std::fs::remove_file(e.docs_dir.join("bad.pdf")).unwrap();
    e.lib.sync_documents(&e.docs_dir).unwrap();
    let docs = e.lib.list_documents().unwrap();
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].file_name, "a.txt");
    assert!(!e.lib.search("crank", 5).unwrap().is_empty());
    assert!(e.lib.search("bravo", 5).unwrap().is_empty());

    // A missing folder drops everything.
    e.lib.sync_documents(&e.docs_dir.join("gone")).unwrap();
    assert!(e.lib.list_documents().unwrap().is_empty());
}

#[test]
fn documents_persist_across_reopen() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("documents.sqlite");
    let f = tmp.path().join("n.txt");
    std::fs::write(&f, "Persistent note about fuel.").unwrap();
    {
        let lib = Library::open(&tmp.path().join("none.sqlite"), &db).unwrap();
        lib.add_document(&f).unwrap();
    }
    let lib = Library::open(&tmp.path().join("none.sqlite"), &db).unwrap();
    assert_eq!(lib.list_documents().unwrap().len(), 1);
    assert_eq!(lib.search("fuel", 5).unwrap().len(), 1);
}

#[test]
fn tool_search_is_compact_and_records_nothing() {
    let e = env();
    let mut t = CitationTracker::new();
    let out = tools::execute(&e.lib, &mut t, "search_library", r#"{"query": "shelter"}"#);
    assert!(t.is_empty(), "search must not count as opened");
    assert!(out.show.is_none());
    let hits = out.content.matches("id: ").count();
    assert!((1..=tools::SEARCH_HITS).contains(&hits), "{}", out.content);
    // At most two passages per article.
    assert!(out.content.matches("id: gov-shelter").count() <= 2);
    assert!(out.content.len() < 5 * (tools::SEARCH_TEXT_CHARS + 200) + 300);

    let none = tools::execute(&e.lib, &mut t, "search_library", r#"{"query": "zzzqqq"}"#);
    assert!(none.content.starts_with("No results"));
    let bad = tools::execute(&e.lib, &mut t, "search_library", "{}");
    assert!(bad.content.starts_with("Error"));
}

#[test]
fn tool_read_records_and_windows_long_articles() {
    let e = env();
    let mut t = CitationTracker::new();
    let out = tools::execute(&e.lib, &mut t, "read_article", r#"{"id": "gov-water"}"#);
    assert!(out.content.contains("Store one gallon"));
    assert!(out.content.contains("Source: https://www.ready.gov/water"));
    assert_eq!(t.opened(), &[("gov-water".to_string(), None)]);

    let out = tools::execute(
        &e.lib,
        &mut t,
        "read_article",
        r#"{"id": "gov-shelter", "passage": 20}"#,
    );
    assert!(
        out.content.chars().count() <= tools::READ_BUDGET_CHARS + 600,
        "{}",
        out.content.len()
    );
    assert!(out.content.contains("[passage 20]"));
    assert!(out.content.contains("Showing passages"));
    assert!(!out.content.contains("[passage 0]"));

    let missing = tools::execute(&e.lib, &mut t, "read_article", r#"{"id": "nope"}"#);
    assert!(missing.content.starts_with("Error: no article"));
    assert_eq!(t.opened().len(), 2);
}

#[test]
fn tool_show_returns_ui_request() {
    let e = env();
    let mut t = CitationTracker::new();
    let out = tools::execute(
        &e.lib,
        &mut t,
        "show_article",
        r#"{"id": "medline-co", "passage": "0"}"#,
    );
    assert_eq!(out.show, Some(("medline-co".to_string(), Some(0))));
    assert_eq!(t.opened(), &[("medline-co".to_string(), Some(0))]);
    // Out-of-range passage is dropped, not passed to the UI.
    let out = tools::execute(
        &e.lib,
        &mut t,
        "show_article",
        r#"{"id": "gov-water", "passage": 99}"#,
    );
    assert_eq!(out.show, Some(("gov-water".to_string(), None)));
    let unknown = tools::execute(&e.lib, &mut t, "no_such_tool", "{}");
    assert!(unknown.content.contains("no tool named"));
    assert!(unknown.show.is_none());
}

#[test]
fn sources_only_include_opened_articles() {
    let e = env();
    let mut t = CitationTracker::new();
    // The model searches (sees several articles), reads one, and shows one.
    tools::execute(
        &e.lib,
        &mut t,
        "search_library",
        r#"{"query": "water boil generator shelter"}"#,
    );
    tools::execute(
        &e.lib,
        &mut t,
        "read_article",
        r#"{"id": "gov-water", "passage": 0}"#,
    );
    tools::execute(&e.lib, &mut t, "show_article", r#"{"id": "medline-co"}"#);
    tools::execute(
        &e.lib,
        &mut t,
        "read_article",
        r#"{"id": "invented-article"}"#,
    );

    let sources = t.build_sources(&e.lib).unwrap();
    let ids: Vec<_> = sources.iter().map(|s| s.article_id.as_str()).collect();
    assert_eq!(ids, vec!["gov-water", "medline-co"]);
    assert!(!ids.contains(&"wiki-water"), "searched but never opened");
    assert!(!ids.contains(&"gov-shelter"), "searched but never opened");

    let w = &sources[0];
    assert_eq!(w.title, "Emergency Water");
    assert_eq!(w.local_link, "prep://library/gov-water#0");
    assert_eq!(w.passage, Some(0));
    assert_eq!(w.source_url.as_deref(), Some("https://www.ready.gov/water"));
    assert_eq!(w.license.as_deref(), Some("public-domain"));
    let m = &sources[1];
    assert_eq!(m.local_link, "prep://library/medline-co");
    assert_eq!(
        m.credit.as_deref(),
        Some("Courtesy of MedlinePlus from the National Library of Medicine")
    );

    // A model-written list naming an article it never opened is stripped, and the
    // built sources still do not include it.
    let answer = "Boil water for one minute.\n\nSources:\n- Water (encyclopedia)\n- Shelter Guide";
    assert_eq!(strip_model_sources(answer), "Boil water for one minute.");
}

#[test]
fn sources_skip_removed_documents() {
    let e = env();
    let p = e.docs_dir.join("note.txt");
    std::fs::write(&p, "A note about candles.").unwrap();
    let info = e.lib.add_document(&p).unwrap();
    let mut t = CitationTracker::new();
    tools::execute(
        &e.lib,
        &mut t,
        "read_article",
        &format!(r#"{{"id": "{}"}}"#, info.id),
    );
    assert_eq!(t.build_sources(&e.lib).unwrap().len(), 1);
    e.lib.remove_document(&info.id).unwrap();
    assert!(t.build_sources(&e.lib).unwrap().is_empty());
}

#[test]
fn system_prompt_lists_packs_and_rules() {
    let e = env();
    let p = tools::system_prompt(&e.lib).unwrap();
    assert!(p.contains("Mini (4 articles, 2026-11-01)"), "{p}");
    assert!(p.contains("search_library"));
    assert!(p.contains("read_article"));
    assert!(p.contains("no_library_match"));
    assert!(p.contains("general knowledge"));
    assert!(!p.contains('—') && !p.contains('–'));
    assert!(p.len() < 900, "keep it short: {}", p.len());
}

#[test]
fn library_is_usable_across_threads() {
    let e = env();
    let lib = std::sync::Arc::new(e.lib);
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let lib = lib.clone();
            std::thread::spawn(move || lib.search("water", 3).unwrap().len())
        })
        .collect();
    for h in handles {
        assert!(h.join().unwrap() > 0);
    }
}

#[test]
fn no_library_match_drops_sources_even_after_reading() {
    let e = env();
    let mut t = CitationTracker::new();
    tools::execute(&e.lib, &mut t, "read_article", r#"{"id": "gov-water"}"#);
    assert_eq!(t.build_sources(&e.lib).unwrap().len(), 1);
    let out = tools::execute(&e.lib, &mut t, "no_library_match", "{}");
    assert!(out.content.contains("general knowledge"));
    assert!(t.is_general());
    assert!(t.build_sources(&e.lib).unwrap().is_empty());
    let defs = tools::definitions().to_string();
    assert!(defs.contains("no_library_match"));
}

#[test]
fn grounded_sources_follow_the_answer_not_the_opens() {
    let e = env();
    let water = e.lib.read_article("gov-water").unwrap().unwrap();
    let excerpt = water.passages[0].text.clone();

    // Opened an article, then answered about something else: no sources.
    let mut t = CitationTracker::new();
    tools::execute(&e.lib, &mut t, "read_article", r#"{"id": "gov-water"}"#);
    let general = "Make a loop, pass the working end around the standing part, and pull it tight.";
    assert!(t.grounded_sources(&e.lib, general).unwrap().is_empty());
    // Same opens, answer built from the article: cited.
    let cited = t.grounded_sources(&e.lib, &excerpt).unwrap();
    assert_eq!(cited.len(), 1);
    assert_eq!(cited[0].article_id, "gov-water");

    // Only searched, never opened, but answered from the snippet: still cited.
    let mut t = CitationTracker::new();
    let words: Vec<&str> = excerpt.split_whitespace().take(6).collect();
    tools::execute(
        &e.lib,
        &mut t,
        "search_library",
        &serde_json::json!({ "query": words.join(" ") }).to_string(),
    );
    assert!(t.opened().is_empty());
    let ids: Vec<String> = t
        .grounded_sources(&e.lib, &excerpt)
        .unwrap()
        .into_iter()
        .map(|s| s.article_id)
        .collect();
    assert!(ids.contains(&"gov-water".to_string()), "{ids:?}");
}

/// A pack for the sources tests: a long manual whose passage about knots is far from
/// its start, and a short kit article.
fn grounding_env() -> (TempDir, Library) {
    let tmp = tempfile::tempdir().unwrap();
    let pack = tmp.path().join("src/g");
    std::fs::create_dir_all(&pack).unwrap();
    write(
        &pack,
        "pack.toml",
        "id = \"g\"\nname = \"G\"\ndate = \"2026-11-01\"\n",
    );
    let topics = [
        "tents",
        "tarps",
        "stoves",
        "lanterns",
        "compasses",
        "maps",
        "boots",
        "socks",
        "gloves",
        "hats",
        "packs",
        "canteens",
        "filters",
        "radios",
        "batteries",
        "whistles",
        "mirrors",
        "flares",
        "blankets",
        "cots",
        "shovels",
        "axes",
        "saws",
        "ropes",
        "ladders",
        "buckets",
        "jars",
        "lids",
        "pots",
        "pans",
    ];
    let mut body = String::new();
    for (i, t) in topics.iter().enumerate() {
        let text = if i == 25 {
            "To tie a bowline knot, pass the running end up through the small loop from underneath, around the standing part, and back down through the loop. Pull the standing part and the bight tight. The bowline makes a fixed loop that does not slip and unties easily after carrying a heavy load.".to_string()
        } else {
            format!(
                "Care of {t}: keep the {t} dry, clean, and stored in a cool place. Check the {t} for wear each season, and replace worn {t} before a trip. "
            )
        };
        body.push_str(&format!(
            "## Part {i}\n\n{}\n\n",
            text.repeat(if i == 25 { 4 } else { 9 })
        ));
    }
    write(
        &pack,
        "manual.md",
        &format!(
            "---\nid: field-manual\ntitle: Field Manual\nsource_url: https://www.example.gov/manual\nlicense: public-domain\n---\n\n{body}"
        ),
    );
    write(
        &pack,
        "kit.md",
        "---\nid: kit\ntitle: Emergency Kit\nsource_url: https://www.example.gov/kit\nlicense: public-domain\n---\n\nStore one gallon of water per person per day for at least three days. Keep a flashlight, a battery radio, and a first aid kit with the water.\n",
    );
    let out = tmp.path().join("stick/library");
    let report = build::build_library(&[pack], &out).unwrap();
    let lib = Library::open(&report.index, &tmp.path().join("documents.sqlite")).unwrap();
    (tmp, lib)
}

const BOWLINE_ANSWER: &str = "To tie a bowline knot, pass the running end up through the small loop from underneath, then around the standing part, and back down through the loop. Pull it tight. It makes a fixed loop that does not slip and unties easily.";

#[test]
fn an_article_the_model_never_saw_is_never_cited() {
    let (_tmp, lib) = grounding_env();
    let manual = lib.read_article("field-manual").unwrap().unwrap();
    assert!(manual.passages.len() > 20, "{}", manual.passages.len());
    // The model only read the kit article. The answer matches the manual word for
    // word, but the manual was never shown, so nothing is cited.
    let mut t = CitationTracker::new();
    tools::execute(&lib, &mut t, "read_article", r#"{"id": "kit"}"#);
    assert!(t.grounded_sources(&lib, BOWLINE_ANSWER).unwrap().is_empty());
    // Showing an article to the user is not the model reading it.
    tools::execute(&lib, &mut t, "show_article", r#"{"id": "field-manual"}"#);
    assert!(t.grounded_sources(&lib, BOWLINE_ANSWER).unwrap().is_empty());
}

#[test]
fn an_opened_long_article_is_scored_on_the_text_shown_not_the_whole_article() {
    let (_tmp, lib) = grounding_env();
    let knots = lib
        .read_article("field-manual")
        .unwrap()
        .unwrap()
        .passages
        .iter()
        .find(|p| p.text.contains("bowline"))
        .map(|p| p.index)
        .unwrap();
    // Opened at the start: the knot passage is far past what read_article returned.
    let mut t = CitationTracker::new();
    let out = tools::execute(&lib, &mut t, "read_article", r#"{"id": "field-manual"}"#);
    assert!(
        !out.content.contains("bowline"),
        "window reached the knot passage"
    );
    assert!(t.grounded_sources(&lib, BOWLINE_ANSWER).unwrap().is_empty());
    // An unrelated answer after opening the long article: not cited either.
    let general = "The capital of Australia is Canberra, chosen as a compromise between Sydney and Melbourne.";
    assert!(t.grounded_sources(&lib, general).unwrap().is_empty());

    // Opened at the knot passage: cited, and linked at that passage.
    let args = serde_json::json!({ "id": "field-manual", "passage": knots }).to_string();
    tools::execute(&lib, &mut t, "read_article", &args);
    let cited = t.grounded_sources(&lib, BOWLINE_ANSWER).unwrap();
    assert_eq!(cited.len(), 1, "{cited:?}");
    assert_eq!(cited[0].article_id, "field-manual");
    assert_eq!(cited[0].passage, Some(knots));
    let report = t.grounding(&lib, BOWLINE_ANSWER).unwrap();
    assert!(report[0].score >= 0.8, "{report:?}");
}

#[test]
fn a_passage_the_answer_quotes_is_cited() {
    let (_tmp, lib) = grounding_env();
    let mut t = CitationTracker::new();
    tools::execute(
        &lib,
        &mut t,
        "search_library",
        r#"{"query": "gallon water per person"}"#,
    );
    assert!(t.opened().is_empty());
    let answer = "Store one gallon of water per person per day for at least three days, and keep a flashlight and a battery radio with it.";
    let cited = t.grounded_sources(&lib, answer).unwrap();
    assert_eq!(
        cited
            .iter()
            .map(|s| s.article_id.as_str())
            .collect::<Vec<_>>(),
        vec!["kit"]
    );
    // A general answer after the same search: no sources.
    let general = "Pancakes need flour, sugar, baking powder, milk, an egg, and melted butter.";
    assert!(t.grounded_sources(&lib, general).unwrap().is_empty());
}

#[test]
fn wikipedia_full_ranks_below_the_emergency_packs() {
    let tmp = tempfile::tempdir().unwrap();
    let mini = make_pack(tmp.path());
    let full = tmp.path().join("src/wikipedia-full");
    std::fs::create_dir_all(&full).unwrap();
    write(
        &full,
        "pack.toml",
        "id = \"wikipedia-full\"\nname = \"Full Wikipedia\"\ndate = \"2026-11-14\"\n",
    );
    write(
        &full,
        "boil.md",
        "---\nid: wikipedia-boiling\ntitle: Boiling water\nsource_url: https://en.wikipedia.org/wiki/Boiling\nlicense: CC-BY-SA-4.0\ncredit: Wikipedia contributors\n---\n\nBoil water for one full minute. Boil water to make water safe. Boiling water for one minute makes water safe.\n",
    );
    let out = tmp.path().join("lib");
    let report = build::build_library(&[mini, full], &out).unwrap();
    let lib = Library::open(&report.index, &tmp.path().join("documents.sqlite")).unwrap();
    let q = "boil water one full minute safe";
    let score = |lib: &Library, id: &str| {
        lib.search(q, 5)
            .unwrap()
            .into_iter()
            .find(|h| h.article_id == id)
            .map(|h| h.score)
            .unwrap()
    };
    let mut cfg = lib.hybrid_config();
    cfg.reference_pack_weight = 1.0;
    lib.set_hybrid_config(cfg);
    let (wiki_even, gov_even) = (score(&lib, "wikipedia-boiling"), score(&lib, "gov-water"));
    // By default a Wikipedia Full passage scores half; the emergency pack's does not change.
    cfg.reference_pack_weight = prepstick_library::hybrid::REFERENCE_PACK_WEIGHT;
    lib.set_hybrid_config(cfg);
    let wiki = score(&lib, "wikipedia-boiling");
    assert!((wiki - wiki_even * 0.5).abs() < 1e-9, "{wiki} {wiki_even}");
    assert!((score(&lib, "gov-water") - gov_even).abs() < 1e-9);
    assert_eq!(lib.search(q, 5).unwrap()[0].article_id, "gov-water");
}

#[test]
fn historical_books_rank_below_and_are_labeled() {
    let tmp = tempfile::tempdir().unwrap();
    let mini = make_pack(tmp.path());
    let books = tmp.path().join("src/self-reliance");
    std::fs::create_dir_all(&books).unwrap();
    write(
        &books,
        "pack.toml",
        "id = \"self-reliance\"\nname = \"Self-Reliance Books\"\ndate = \"2026-11-16\"\n",
    );
    write(
        &books,
        "boil.md",
        "---\nid: gutenberg-1-boiling\ntitle: \"Cottage Economy (1833): Water\"\nsource_url: https://www.gutenberg.org/ebooks/1\nlicense: public-domain\ncredit: \"Historical book: Cottage Economy, by William Cobbett, 1833. Public domain in the United States (published before 1931).\"\n---\n\nBoil water for one full minute. Boil water to make water safe. Boiling water for one minute makes water safe.\n",
    );
    let out = tmp.path().join("lib");
    let report = build::build_library(&[mini, books], &out).unwrap();
    let lib = Library::open(&report.index, &tmp.path().join("documents.sqlite")).unwrap();

    // Ranked like a reference pack: half score, below the emergency article.
    let q = "boil water one full minute safe";
    let hits = lib.search(q, 5).unwrap();
    assert_eq!(hits[0].article_id, "gov-water");
    assert!(hits.iter().any(|h| h.article_id == "gutenberg-1-boiling"));

    // The model sees the label in search results and when it reads the article.
    let mut t = CitationTracker::new();
    let out = tools::execute(
        &lib,
        &mut t,
        "search_library",
        r#"{"query": "boil water one full minute"}"#,
    );
    assert!(
        out.content
            .contains("Cottage Economy (1833): Water (historical book)"),
        "{}",
        out.content
    );
    let read = tools::execute(
        &lib,
        &mut t,
        "read_article",
        r#"{"id": "gutenberg-1-boiling"}"#,
    );
    assert!(
        read.content.contains(tools::HISTORICAL_NOTE),
        "{}",
        read.content
    );
    let gov = tools::execute(&lib, &mut t, "read_article", r#"{"id": "gov-water"}"#);
    assert!(!gov.content.contains("Historical book"));

    // The system prompt asks for current sources only when such a pack is installed.
    let p = tools::system_prompt(&lib).unwrap();
    assert!(p.contains(tools::HISTORICAL_RULE), "{p}");
    assert!(!p.contains('—') && !p.contains('–'));
    let plain = env();
    assert!(
        !tools::system_prompt(&plain.lib)
            .unwrap()
            .contains("historical")
    );

    // Citations carry the label; other sources do not send the field.
    let sources = t.build_sources(&lib).unwrap();
    let book = sources
        .iter()
        .find(|s| s.article_id == "gutenberg-1-boiling")
        .unwrap();
    assert!(book.historical);
    let json = serde_json::to_value(book).unwrap();
    assert_eq!(json["historical"], true);
    let other = sources
        .iter()
        .find(|s| s.article_id == "gov-water")
        .unwrap();
    assert!(!other.historical);
    assert!(
        serde_json::to_value(other)
            .unwrap()
            .get("historical")
            .is_none()
    );
}

#[test]
fn historical_notes_leave_grounding_only_when_a_historical_book_was_shown() {
    let answer = "Store one gallon of water per person per day. Boil water for one full minute to make it safe.";
    let note = "\n\nHistorically, sailors carried casks of rum and salted pork aboard frigates.";
    let score = |lib: &Library, id: &str, text: &str| {
        let mut t = CitationTracker::new();
        tools::execute(lib, &mut t, "read_article", &format!(r#"{{"id": "{id}"}}"#));
        t.grounding(lib, text)
            .unwrap()
            .iter()
            .find(|g| g.article_id == id)
            .unwrap()
            .score
    };

    // No historical book shown: a paragraph about history still counts.
    let e = env();
    let plain = score(&e.lib, "gov-water", answer);
    let with_note = score(&e.lib, "gov-water", &format!("{answer}{note}"));
    assert!(with_note < plain, "{with_note} {plain}");

    // A historical book shown: the model's note is left out of the match.
    let tmp = tempfile::tempdir().unwrap();
    let mini = make_pack(tmp.path());
    let books = tmp.path().join("src/self-reliance");
    std::fs::create_dir_all(&books).unwrap();
    write(
        &books,
        "pack.toml",
        "id = \"self-reliance\"\nname = \"Self-Reliance Books\"\ndate = \"2026-11-16\"\n",
    );
    write(
        &books,
        "boil.md",
        "---\nid: gutenberg-1-boiling\ntitle: \"Cottage Economy (1833): Water\"\nsource_url: https://www.gutenberg.org/ebooks/1\nlicense: public-domain\n---\n\nStore one gallon of water per person per day. Boil water for one full minute to make it safe.\n",
    );
    let report = build::build_library(&[mini, books], &tmp.path().join("lib")).unwrap();
    let lib = Library::open(&report.index, &tmp.path().join("documents.sqlite")).unwrap();
    let book = score(&lib, "gutenberg-1-boiling", answer);
    let book_note = score(&lib, "gutenberg-1-boiling", &format!("{answer}{note}"));
    assert!((book - book_note).abs() < 1e-9, "{book} {book_note}");
}
