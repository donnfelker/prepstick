//! `library-build fallback`: the "Read Without the App" folder at the stick root.
//!
//! Plain HTML pages that open from `file://` in any browser, with no scripts and no
//! network: the Quick Topics (the same list as the app's Library page,
//! `ui/src/lib/quickTopics.json`) and their articles with pictures, and the key
//! original PDFs. For a computer where the app will not start. See
//! `docs/fallback-folder.md` and `docs/decisions/2026-11-16-no-app-fallback-folder.md`.
//!
//! ```text
//! library-build fallback --library dev-stick/library --out "dev-stick/Read Without the App"
//! ```
//!
//! Layout of `<out>/`:
//!
//! ```text
//! index.html            Quick Topics, the PDF list, when to use this folder
//! credits.html          source, license and credit of every page and PDF
//! style.css
//! topics/<slug>.html    one per Quick Topic: its articles
//! articles/<id>.html    one per article
//! images/<pack>/<file>  pictures used by the articles
//! pdf/<file>.pdf        the original PDFs
//! .prepstick-fallback   what was built (JSON); marks the folder as ours
//! ```

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Args;
use prepstick_library::{Article, ArticleQuery, Library, bundled};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};

/// Written last; a folder holding it may be replaced by a new build.
pub const MARKER: &str = ".prepstick-fallback";
/// The update component id that carries this folder (a required component).
pub const COMPONENT_ID: &str = "fallback";

const QUICK_TOPICS_JSON: &str = include_str!("../../../ui/src/lib/quickTopics.json");
const STYLE_CSS: &str = include_str!("fallback.css");

#[derive(Args, Debug, Clone)]
pub struct FallbackArgs {
    /// The stick's `library/` folder (`index/` and `packs/` with images and originals).
    #[arg(long)]
    pub library: PathBuf,
    /// Output folder, normally `<stick>/Read Without the App`. A folder from an earlier
    /// run is replaced; any other non-empty folder is refused.
    #[arg(long)]
    pub out: PathBuf,
    /// Packs to take articles and PDFs from (repeatable). Default: essentials.
    #[arg(long = "pack")]
    pub packs: Vec<String>,
    /// Fewest articles per topic: a topic whose category has fewer gets the best
    /// search hits added.
    #[arg(long, default_value_t = 10)]
    pub per_topic: usize,
    /// Most articles a category topic keeps.
    #[arg(long, default_value_t = 400)]
    pub max_per_topic: usize,
    /// Browse categories left out of the search hits that fill a topic (repeatable).
    /// Default: Medicines (drug labels match many everyday words; they stay under the
    /// Medicines topic).
    #[arg(long, default_values_t = ["Medicines".to_string()])]
    pub search_skip_category: Vec<String>,
    /// Quick Topics JSON (default: the app's list, built in).
    #[arg(long)]
    pub topics: Option<PathBuf>,
    /// Original PDFs to keep, by file name (repeatable). Default: every original of the packs.
    #[arg(long = "pdf")]
    pub pdfs: Vec<String>,
    /// Fail when the folder is larger than this many MB (10^6 bytes).
    #[arg(long, default_value_t = 300)]
    pub budget_mb: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuickTopic {
    pub label: String,
    pub query: String,
    #[serde(default)]
    pub categories: Vec<String>,
}

pub fn quick_topics(src: Option<&Path>) -> Result<Vec<QuickTopic>> {
    let text = match src {
        Some(p) => {
            std::fs::read_to_string(p).with_context(|| format!("reading {}", p.display()))?
        }
        None => QUICK_TOPICS_JSON.to_string(),
    };
    let t: Vec<QuickTopic> =
        serde_json::from_str(&text).context("parsing the Quick Topics JSON")?;
    if t.is_empty() {
        bail!("the Quick Topics list is empty");
    }
    Ok(t)
}

/// What `.prepstick-fallback` records, and what the command prints.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub component: String,
    pub packs: Vec<String>,
    pub topics: Vec<TopicReport>,
    pub articles: usize,
    pub images: usize,
    pub pdfs: Vec<String>,
    pub files: usize,
    pub bytes: u64,
    pub image_bytes: u64,
    pub pdf_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TopicReport {
    pub label: String,
    pub file: String,
    /// The category it opened, when one matched.
    pub category: Option<String>,
    pub articles: usize,
}

struct Topic {
    label: String,
    slug: String,
    category: Option<String>,
    articles: Vec<String>,
}

#[derive(Debug, Clone)]
struct Pdf {
    pack: String,
    /// `originals/<file>.pdf` inside the pack folder.
    path: String,
    file: String,
    title: String,
    credit: Option<String>,
    license: Option<String>,
    source_url: Option<String>,
    bytes: u64,
}

pub fn run(args: &FallbackArgs) -> Result<Report> {
    let packs = if args.packs.is_empty() {
        vec!["essentials".to_string()]
    } else {
        args.packs.clone()
    };
    let topics_in = quick_topics(args.topics.as_deref())?;
    let index_dir = args.library.join("index");
    let open_path = match packs.as_slice() {
        [one] if bundled::pack_index_file(&index_dir, one).is_file() => {
            bundled::pack_index_file(&index_dir, one)
        }
        _ => index_dir.clone(),
    };
    let docs = std::env::temp_dir().join(format!(
        "library-build-fallback-{}.sqlite",
        std::process::id()
    ));
    let lib = Library::open(&open_path, &docs)?;
    let result = build(args, &packs, &topics_in, &lib);
    drop(lib);
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", docs.display()));
    }
    result
}

fn build(
    args: &FallbackArgs,
    packs: &[String],
    topics_in: &[QuickTopic],
    lib: &Library,
) -> Result<Report> {
    let known: Vec<_> = lib.packs()?;
    let mut pack_dirs = HashMap::new();
    for p in packs {
        let info = known
            .iter()
            .find(|k| &k.id == p)
            .with_context(|| format!("pack {p} is not in {}", args.library.display()))?;
        pack_dirs.insert(
            p.clone(),
            args.library
                .join("packs")
                .join(format!("{}-{}", info.id, info.date)),
        );
    }

    // Topics and their articles.
    let mut cats: Vec<(String, String)> = Vec::new(); // (pack, name)
    for p in packs {
        for c in lib.categories(Some(p))? {
            cats.push((c.pack, c.name));
        }
    }
    let mut weighted = HashMap::new();
    for f in lib.index_files() {
        weighted.extend(weighted_ids(&f)?);
    }
    let mut topics = Vec::new();
    let mut slugs = HashSet::new();
    for t in topics_in {
        let mut slug = slugify(&t.label);
        while !slugs.insert(slug.clone()) {
            slug.push('-');
        }
        let mut ids: Vec<String> = Vec::new();
        let mut category = None;
        for want in &t.categories {
            if let Some((pack, name)) = cats.iter().find(|(_, n)| n.eq_ignore_ascii_case(want)) {
                category = Some(name.clone());
                let mut offset = 0;
                loop {
                    let page = lib.list_articles(&ArticleQuery {
                        pack: Some(pack.clone()),
                        category: Some(name.clone()),
                        offset,
                        limit: prepstick_library::BROWSE_MAX_LIMIT,
                        ..Default::default()
                    })?;
                    let n = page.articles.len() as u64;
                    ids.extend(page.articles.into_iter().map(|a| a.id));
                    offset += n;
                    if n == 0 || offset >= page.total {
                        break;
                    }
                }
                ids.truncate(args.max_per_topic);
                break;
            }
        }
        if ids.len() < args.per_topic {
            // Search hits from the weighted sources (government guides, labels) first,
            // then the rest (WikiMed), each in search order.
            let hits: Vec<_> = lib
                .search(&t.query, 100)?
                .into_iter()
                .filter(|h| {
                    h.origin == "library" && h.pack.as_ref().is_some_and(|p| packs.contains(p))
                })
                .collect();
            for pass in [true, false] {
                for h in &hits {
                    if ids.len() >= args.per_topic {
                        break;
                    }
                    let cat = weighted.get(&h.article_id);
                    let skip = cat.is_some_and(|c| {
                        args.search_skip_category
                            .iter()
                            .any(|s| s.eq_ignore_ascii_case(c))
                    });
                    if cat.is_some() == pass && !skip && !ids.contains(&h.article_id) {
                        ids.push(h.article_id.clone());
                    }
                }
            }
        }
        topics.push(Topic {
            label: t.label.clone(),
            slug,
            category,
            articles: ids,
        });
    }

    // PDFs.
    let mut pdfs = Vec::new();
    for f in lib.index_files() {
        pdfs.extend(originals_in(&f, packs)?);
    }
    if !args.pdfs.is_empty() {
        for want in &args.pdfs {
            if !pdfs.iter().any(|p| &p.file == want) {
                bail!("--pdf {want}: no original with that file name in packs {packs:?}");
            }
        }
        pdfs.retain(|p| args.pdfs.contains(&p.file));
    }
    for p in &mut pdfs {
        let src = pack_dirs[&p.pack].join(&p.path);
        p.bytes = std::fs::metadata(&src)
            .with_context(|| format!("original PDF {} is missing", src.display()))?
            .len();
    }

    // Write into a fresh folder beside the output, then swap it in.
    let out = &args.out;
    if out.exists() && !out.join(MARKER).is_file() && std::fs::read_dir(out)?.next().is_some() {
        bail!(
            "{} is not empty and was not made by library-build fallback; refusing to replace it",
            out.display()
        );
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".{}.tmp-{}",
        out.file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default(),
        std::process::id()
    ));
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp)?;
    }
    for d in ["topics", "articles", "images", "pdf"] {
        std::fs::create_dir_all(tmp.join(d))?;
    }

    let pdf_by_path: HashMap<(String, String), &Pdf> = pdfs
        .iter()
        .map(|p| ((p.pack.clone(), p.path.clone()), p))
        .collect();
    let mut report = Report {
        component: COMPONENT_ID.to_string(),
        packs: packs.to_vec(),
        ..Default::default()
    };
    let mut written: BTreeMap<String, (String, Article)> = BTreeMap::new(); // id -> (file, article)
    let mut images_done: HashSet<String> = HashSet::new();
    let mut first_topic: HashMap<String, usize> = HashMap::new();
    for (ti, t) in topics.iter().enumerate() {
        for id in &t.articles {
            first_topic.entry(id.clone()).or_insert(ti);
        }
    }
    let mut file_names: HashSet<String> = HashSet::new();
    for t in &topics {
        for id in &t.articles {
            if written.contains_key(id) {
                continue;
            }
            let Some(a) = lib.read_article(id)? else {
                continue;
            };
            let mut file = format!("{}.html", file_stem(id));
            while !file_names.insert(file.clone()) {
                file = format!("{}-{}.html", file_stem(id), file_names.len());
            }
            written.insert(id.clone(), (file, a));
        }
    }
    for (id, (file, a)) in &written {
        let pack = a.pack.clone().unwrap_or_default();
        let pack_dir = pack_dirs.get(&pack);
        let topic = &topics[first_topic[id]];
        let pdf = a
            .original
            .as_ref()
            .and_then(|o| pdf_by_path.get(&(o.pack.clone(), o.path.clone())).copied());
        let mut pics = Vec::new();
        let html = article_page(a, topic, pdf, |path| {
            // Copy each picture once; leave out any that is missing.
            let dir = pack_dir?;
            let name = Path::new(path).file_name()?.to_string_lossy().into_owned();
            let rel = format!("images/{}/{}", file_stem(&pack), name);
            if images_done.contains(&rel) {
                return Some(format!("../{rel}"));
            }
            let src = dir.join(path);
            if !src.is_file() {
                eprintln!("warning: {} has no picture {}", id, src.display());
                return None;
            }
            pics.push((src, rel.clone()));
            images_done.insert(rel.clone());
            Some(format!("../{rel}"))
        });
        for (src, rel) in pics {
            let dst = tmp.join(&rel);
            std::fs::create_dir_all(dst.parent().unwrap())?;
            std::fs::copy(&src, &dst).with_context(|| format!("copying {}", src.display()))?;
            report.image_bytes += std::fs::metadata(&dst)?.len();
        }
        std::fs::write(tmp.join("articles").join(file), html)?;
    }
    report.articles = written.len();
    report.images = images_done.len();

    for t in &topics {
        let rows: Vec<(&str, &Article)> = t
            .articles
            .iter()
            .filter_map(|id| written.get(id).map(|(f, a)| (f.as_str(), a)))
            .collect();
        std::fs::write(
            tmp.join("topics").join(format!("{}.html", t.slug)),
            topic_page(t, &rows),
        )?;
        report.topics.push(TopicReport {
            label: t.label.clone(),
            file: format!("topics/{}.html", t.slug),
            category: t.category.clone(),
            articles: rows.len(),
        });
    }

    for p in &pdfs {
        let src = pack_dirs[&p.pack].join(&p.path);
        std::fs::copy(&src, tmp.join("pdf").join(&p.file))
            .with_context(|| format!("copying {}", src.display()))?;
        report.pdf_bytes += p.bytes;
        report.pdfs.push(p.file.clone());
    }

    std::fs::write(tmp.join("style.css"), STYLE_CSS)?;
    std::fs::write(tmp.join("index.html"), index_page(&report, &pdfs))?;
    std::fs::write(tmp.join("credits.html"), credits_page(&written, &pdfs))?;

    let (files, bytes) = folder_size(&tmp)?;
    report.files = files + 1;
    report.bytes = bytes;
    let marker = serde_json::to_string_pretty(&report)?;
    report.bytes += marker.len() as u64;
    let marker = serde_json::to_string_pretty(&report)?;
    std::fs::write(tmp.join(MARKER), &marker)?;

    let budget = args.budget_mb * 1_000_000;
    if report.bytes > budget {
        std::fs::remove_dir_all(&tmp)?;
        bail!(
            "the folder would be {:.1} MB, over the {} MB budget",
            report.bytes as f64 / 1e6,
            args.budget_mb
        );
    }
    if out.exists() {
        std::fs::remove_dir_all(out).with_context(|| format!("replacing {}", out.display()))?;
    }
    std::fs::rename(&tmp, out).with_context(|| format!("moving into {}", out.display()))?;
    Ok(report)
}

fn open_index(index: &Path) -> Result<rusqlite::Connection> {
    rusqlite::Connection::open_with_flags(
        index,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("opening {}", index.display()))
}

/// Articles with a search weight above 1 (the government guides and drug labels; WikiMed
/// is 1.0), with their browse category.
fn weighted_ids(index: &Path) -> Result<HashMap<String, String>> {
    let conn = open_index(index)?;
    let mut stmt = conn.prepare("SELECT id, category FROM articles WHERE weight > 1.0")?;
    let ids = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    Ok(ids)
}

/// The original PDFs of `packs` in one index file, grouped by browse category.
fn originals_in(index: &Path, packs: &[String]) -> Result<Vec<Pdf>> {
    let conn = open_index(index)?;
    let has_original: bool = conn
        .prepare("SELECT 1 FROM pragma_table_info('articles') WHERE name = 'original'")?
        .exists([])?;
    if !has_original {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT pack, original, COUNT(*), MIN(title), MIN(category), MIN(credit), MIN(license),
                MIN(source_url)
         FROM articles WHERE original IS NOT NULL AND pack IS NOT NULL
         GROUP BY pack, original ORDER BY MIN(category), original",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    for (pack, path, n, title, category, credit, license, source_url) in rows {
        if !packs.contains(&pack) {
            continue;
        }
        let Some(file) = Path::new(&path)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
        else {
            continue;
        };
        if !file.to_ascii_lowercase().ends_with(".pdf") {
            continue;
        }
        let group = category.unwrap_or_else(|| title.clone());
        // One article per PDF: its title names the PDF. Many: the manual's category does.
        let title = if n == 1 { title } else { group };
        out.push(Pdf {
            pack,
            path,
            file,
            title,
            credit,
            license,
            source_url,
            bytes: 0,
        });
    }
    Ok(out)
}

fn folder_size(dir: &Path) -> Result<(usize, u64)> {
    let mut files = 0;
    let mut bytes = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let m = e.metadata()?;
            if m.is_dir() {
                stack.push(e.path());
            } else {
                files += 1;
                bytes += m.len();
            }
        }
    }
    Ok((files, bytes))
}

// ---- HTML ----

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// A safe file name stem: lowercase letters, digits, `-`, `_` and `.`; anything else
/// becomes `-`.
pub fn file_stem(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let s = s.trim_start_matches('.').to_string();
    if s.is_empty() { "article".into() } else { s }
}

pub fn slugify(label: &str) -> String {
    let mut s = String::new();
    for c in label.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
        } else if !s.ends_with('-') {
            s.push('-');
        }
    }
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "topic".into() } else { s }
}

fn license_label(l: Option<&str>) -> String {
    match l {
        None | Some("") => "License not given".into(),
        Some("public-domain") => "Public domain".into(),
        Some(x) => x.to_string(),
    }
}

/// Short source name for lists: the host of the source URL without `www.`.
fn source_name(url: Option<&str>) -> Option<String> {
    let u = url?;
    let rest = u.split_once("://").map(|(_, r)| r).unwrap_or(u);
    let host = rest
        .split(['/', '?', '#'])
        .next()?
        .trim_start_matches("www.");
    (!host.is_empty()).then(|| host.to_string())
}

fn page(title: &str, depth: usize, body: &str) -> String {
    let up = "../".repeat(depth);
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src 'self' file:; style-src 'self' file:\">\n\
<meta name=\"referrer\" content=\"no-referrer\">\n\
<title>{t}</title>\n<link rel=\"stylesheet\" href=\"{up}style.css\">\n</head>\n<body>\n\
<header class=\"top\"><a class=\"brand\" href=\"{up}index.html\">PREP <b>STICK</b></a>\
<span class=\"chip\"><span class=\"sq\"></span>READ WITHOUT THE APP</span></header>\n\
<main>\n{body}</main>\n\
<footer class=\"foot\"><p>This text can be out of date, or wrong for your situation. It is not \
medical, legal, or other professional advice.</p>\
<p><a href=\"{up}index.html\">All topics</a> · <a href=\"{up}credits.html\">Sources and licenses</a></p></footer>\n\
</body>\n</html>\n",
        t = escape(title),
    )
}

fn index_page(report: &Report, pdfs: &[Pdf]) -> String {
    let mut b = String::new();
    b.push_str(
        "<p class=\"label\">00 // READ WITHOUT THE APP</p>\n<h1>Prep Stick library pages</h1>\n\
<p class=\"lead\">Use these pages when the Prep Stick app will not start on this computer. \
They open in any web browser, with no internet and nothing to install. They hold a small part \
of the library: the Quick Topics and their articles, and the original guides as PDF files. \
Search, the full library, chat and maps need the app.</p>\n",
    );
    b.push_str("<h2><span class=\"label\">01 //</span> Quick topics</h2>\n<ul class=\"grid\">\n");
    for (i, t) in report.topics.iter().enumerate() {
        let _ = writeln!(
            b,
            "<li><a href=\"{f}\"><span class=\"num\">{n:02}</span><span class=\"name\">{l}</span>\
<span class=\"count\">{c} {w}</span></a></li>",
            f = escape(&t.file),
            n = i + 1,
            l = escape(&t.label),
            c = t.articles,
            w = if t.articles == 1 {
                "article"
            } else {
                "articles"
            },
        );
    }
    b.push_str("</ul>\n");
    if !pdfs.is_empty() {
        b.push_str(
            "<h2><span class=\"label\">02 //</span> Original guides (PDF)</h2>\n\
<p>The manuals and guides as they were published. Your browser opens PDF files; on an older \
computer a PDF reader may be needed.</p>\n<ul class=\"list\">\n",
        );
        for p in pdfs {
            let _ = writeln!(
                b,
                "<li><a href=\"pdf/{f}\">{t}</a><span class=\"meta\">PDF · {mb:.1} MB</span></li>",
                f = escape(&p.file),
                t = escape(&p.title),
                mb = p.bytes as f64 / 1e6,
            );
        }
        b.push_str("</ul>\n");
    }
    b.push_str(
        "<h2><span class=\"label\">03 //</span> About these pages</h2>\n\
<ul class=\"plain\">\n\
<li>To start the app instead, see README.txt at the top of the stick.</li>\n\
<li>Pages work the same on Windows, Mac and Linux. To print one, use the browser's Print command.</li>\n\
<li>Every page lists its source and license. All of them are on the \
<a href=\"credits.html\">sources and licenses</a> page.</li>\n</ul>\n",
    );
    page("Prep Stick: Read Without the App", 0, &b)
}

fn topic_page(t: &Topic, rows: &[(&str, &Article)]) -> String {
    let mut b = String::new();
    let _ = writeln!(
        b,
        "<nav class=\"crumbs\"><a href=\"../index.html\">All topics</a></nav>\n\
<p class=\"label\">QUICK TOPIC</p>\n<h1>{}</h1>",
        escape(&t.label)
    );
    if rows.is_empty() {
        b.push_str("<p>No articles on this stick for this topic.</p>\n");
    } else {
        b.push_str("<ul class=\"list\">\n");
        for (file, a) in rows {
            let src = source_name(a.source_url.as_deref()).unwrap_or_default();
            let _ = writeln!(
                b,
                "<li><a href=\"../articles/{f}\">{t}</a><span class=\"meta\">{s}</span></li>",
                f = escape(file),
                t = escape(&a.title),
                s = escape(&src.to_uppercase()),
            );
        }
        b.push_str("</ul>\n");
    }
    page(&t.label, 1, &b)
}

fn article_page(
    a: &Article,
    topic: &Topic,
    pdf: Option<&Pdf>,
    mut image: impl FnMut(&str) -> Option<String>,
) -> String {
    let mut b = String::new();
    let _ = writeln!(
        b,
        "<nav class=\"crumbs\"><a href=\"../index.html\">All topics</a> / \
<a href=\"../topics/{s}.html\">{l}</a></nav>\n<h1>{t}</h1>",
        s = escape(&topic.slug),
        l = escape(&topic.label),
        t = escape(&a.title),
    );
    let mut meta = Vec::new();
    if let Some(s) = source_name(a.source_url.as_deref()) {
        meta.push(s.to_uppercase());
    }
    meta.push(license_label(a.license.as_deref()).to_uppercase());
    let _ = writeln!(b, "<p class=\"label\">{}</p>", escape(&meta.join(" · ")));
    if let Some(p) = pdf {
        let first = a.passages.iter().find_map(|p| p.page);
        let _ = writeln!(
            b,
            "<p><a class=\"button\" href=\"../pdf/{f}{pg}\">Open the original PDF</a></p>",
            f = escape(&p.file),
            pg = first.map(|n| format!("#page={n}")).unwrap_or_default(),
        );
    }
    b.push_str("<article>\n");
    let mut last_page = None;
    for (i, p) in a.passages.iter().enumerate() {
        if let (Some(pdf), Some(pg)) = (pdf, p.page)
            && last_page != Some(pg)
        {
            let _ = writeln!(
                b,
                "<p class=\"page\"><a href=\"../pdf/{f}#page={pg}\">PAGE {pg}</a></p>",
                f = escape(&pdf.file)
            );
            last_page = Some(pg);
        }
        let text = if i == 0 {
            strip_title_heading(&p.text, &a.title)
        } else {
            p.text.as_str()
        };
        let paras: Vec<&str> = text.split("\n\n").collect();
        let mut pics: Vec<_> = p.images.iter().collect();
        pics.sort_by_key(|im| im.at);
        let mut from = 0usize;
        for im in pics {
            let at = (im.at as usize).min(paras.len());
            if at > from {
                b.push_str(&render_markdown(&paras[from..at].join("\n\n")));
            }
            from = from.max(at);
            if let Some(src) = image(&im.path) {
                let _ = writeln!(
                    b,
                    "<figure><img src=\"{}\" alt=\"{}\"></figure>",
                    escape(&src),
                    escape(&im.alt)
                );
            }
        }
        if from < paras.len() {
            b.push_str(&render_markdown(&paras[from..].join("\n\n")));
        }
    }
    b.push_str("</article>\n<section class=\"source\">\n<p class=\"label\">SOURCE</p>\n");
    if let Some(u) = &a.source_url {
        let _ = writeln!(b, "<p class=\"url\">{}</p>", escape(u));
    }
    let _ = writeln!(b, "<p>{}</p>", escape(&license_label(a.license.as_deref())));
    if let Some(c) = &a.credit {
        let _ = writeln!(b, "<p>{}</p>", escape(c));
    }
    b.push_str("</section>\n");
    page(&a.title, 1, &b)
}

/// Drop a first `# Heading` line that repeats the end of the article title (the page
/// shows the title already).
fn strip_title_heading<'a>(text: &'a str, title: &str) -> &'a str {
    let t = text.trim_start();
    let (first, rest) = t.split_once('\n').unwrap_or((t, ""));
    if let Some(h) = first.strip_prefix("# ") {
        let h = h.trim().to_lowercase();
        if !h.is_empty() && title.to_lowercase().ends_with(&h) {
            return rest.trim_start_matches('\n');
        }
    }
    text
}

/// Library markdown to HTML with no raw HTML, no links out and no remote pictures:
/// raw HTML is shown as text (comments such as page marks are dropped), links keep
/// their text only, markdown pictures keep their alt text, headings move down one
/// level (the page title is the only `h1`), and single line breaks are kept.
pub fn render_markdown(src: &str) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    let events = Parser::new_ext(src, opts).filter_map(|e| match e {
        Event::Html(h) | Event::InlineHtml(h) => {
            let t = h.trim();
            if t.starts_with("<!--") || t.is_empty() {
                None
            } else {
                Some(Event::Text(h))
            }
        }
        Event::Start(Tag::HtmlBlock) | Event::End(TagEnd::HtmlBlock) => None,
        Event::Start(Tag::Link { .. }) | Event::End(TagEnd::Link) => None,
        Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => None,
        Event::Start(Tag::Heading {
            level,
            id,
            classes,
            attrs,
        }) => Some(Event::Start(Tag::Heading {
            level: demote(level),
            id,
            classes,
            attrs,
        })),
        Event::End(TagEnd::Heading(level)) => Some(Event::End(TagEnd::Heading(demote(level)))),
        Event::SoftBreak => Some(Event::HardBreak),
        other => Some(other),
    });
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, events);
    out
}

fn demote(l: HeadingLevel) -> HeadingLevel {
    match l {
        HeadingLevel::H1 => HeadingLevel::H2,
        HeadingLevel::H2 => HeadingLevel::H3,
        HeadingLevel::H3 => HeadingLevel::H4,
        HeadingLevel::H4 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

fn credits_page(written: &BTreeMap<String, (String, Article)>, pdfs: &[Pdf]) -> String {
    let mut b = String::from(
        "<nav class=\"crumbs\"><a href=\"index.html\">All topics</a></nav>\n\
<h1>Sources and licenses</h1>\n\
<p>Every page in this folder is made from public material. Each one is listed here with \
its source, license and credit line.</p>\n",
    );
    if !pdfs.is_empty() {
        b.push_str("<h2>Original guides (PDF)</h2>\n<ul class=\"credits\">\n");
        for p in pdfs {
            let _ = writeln!(
                b,
                "<li><a href=\"pdf/{f}\">{t}</a><br>{u}{l}{c}</li>",
                f = escape(&p.file),
                t = escape(&p.title),
                u = p
                    .source_url
                    .as_deref()
                    .map(|u| format!("<span class=\"url\">{}</span><br>", escape(u)))
                    .unwrap_or_default(),
                l = escape(&license_label(p.license.as_deref())),
                c = p
                    .credit
                    .as_deref()
                    .map(|c| format!(". {}", escape(c)))
                    .unwrap_or_default(),
            );
        }
        b.push_str("</ul>\n");
    }
    b.push_str("<h2>Articles</h2>\n<ul class=\"credits\">\n");
    let mut rows: Vec<&(String, Article)> = written.values().collect();
    rows.sort_by_key(|x| x.1.title.to_lowercase());
    for (file, a) in rows {
        let _ = writeln!(
            b,
            "<li><a href=\"articles/{f}\">{t}</a><br>{u}{l}{c}</li>",
            f = escape(file),
            t = escape(&a.title),
            u = a
                .source_url
                .as_deref()
                .map(|u| format!("<span class=\"url\">{}</span><br>", escape(u)))
                .unwrap_or_default(),
            l = escape(&license_label(a.license.as_deref())),
            c = a
                .credit
                .as_deref()
                .map(|c| format!(". {}", escape(c)))
                .unwrap_or_default(),
        );
    }
    b.push_str("</ul>\n");
    page("Sources and licenses", 0, &b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_topics_parse() {
        let t = quick_topics(None).unwrap();
        assert!(t.len() >= 10);
        assert!(
            t.iter()
                .any(|t| t.label == "Water" && t.categories == ["Water"])
        );
    }

    #[test]
    fn markdown_has_no_raw_html_links_or_remote_pictures() {
        let html = render_markdown(
            "# Head\n\n<!-- page 4 -->\n\n<script>alert(1)</script>\n\nSee [CDC](https://www.cdc.gov/) \
and ![a cat](https://example.com/cat.png).\nNext line <b>x</b>",
        );
        assert!(html.contains("<h2>Head</h2>"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
        assert!(!html.contains("page 4"), "{html}");
        assert!(!html.contains("href"), "{html}");
        assert!(!html.contains("<img"), "{html}");
        assert!(!html.contains("<b>"), "{html}");
        assert!(html.contains("CDC"));
        assert!(html.contains("a cat"));
        assert!(html.contains("<br />"), "{html}");
    }

    #[test]
    fn names_are_safe() {
        assert_eq!(slugify("CPR and choking"), "cpr-and-choking");
        assert_eq!(slugify("Hypothermia and heat"), "hypothermia-and-heat");
        assert_eq!(file_stem("wikimed-Café/x"), "wikimed-caf--x");
        assert_eq!(file_stem("../../etc"), "-..-etc");
        assert_eq!(file_stem(""), "article");
        assert_eq!(
            source_name(Some("https://www.ready.gov/water")).as_deref(),
            Some("ready.gov")
        );
    }

    #[test]
    fn title_heading_is_dropped_once() {
        assert_eq!(
            strip_title_heading(
                "# Chapter 3: Water\n\nText",
                "ATP 3-50.21, Chapter 3: Water"
            ),
            "Text"
        );
        assert_eq!(
            strip_title_heading("# Other\n\nText", "Water"),
            "# Other\n\nText"
        );
    }

    #[test]
    fn builds_from_the_seed_fixture_with_no_scripts_and_no_broken_links() {
        let seed = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library/seed");
        let tmp = tempfile::tempdir().unwrap();
        let library = tmp.path().join("library");
        prepstick_library::build::build_library(&[seed], &library).unwrap();
        let out = tmp.path().join("Read Without the App");
        let args = FallbackArgs {
            library,
            out: out.clone(),
            packs: vec!["seed".into()],
            per_topic: 3,
            max_per_topic: 400,
            search_skip_category: vec!["Medicines".into()],
            topics: None,
            pdfs: Vec::new(),
            budget_mb: 300,
        };
        let r = run(&args).unwrap();
        assert!(r.articles > 0, "{r:?}");
        assert!(out.join(MARKER).is_file());
        let water = r.topics.iter().find(|t| t.label == "Water").unwrap();
        assert!(water.articles > 0);
        let mut pages = 0;
        let mut stack = vec![out.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.extension().is_none_or(|x| x != "html") {
                    continue;
                }
                pages += 1;
                let html = std::fs::read_to_string(&p).unwrap();
                assert!(!html.contains("<script"), "{}", p.display());
                for part in html.split(['"']).collect::<Vec<_>>().windows(2) {
                    let attr = part[0];
                    if !(attr.ends_with("href=") || attr.ends_with("src=")) {
                        continue;
                    }
                    let link = part[1].split('#').next().unwrap();
                    assert!(!link.contains("://"), "{}: {link}", p.display());
                    assert!(
                        p.parent().unwrap().join(link).exists(),
                        "{}: broken link {link}",
                        p.display()
                    );
                }
            }
        }
        assert!(pages >= 3 + r.articles);

        // A second run replaces the folder; a foreign folder is refused.
        run(&args).unwrap();
        let other = tmp.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("keep.txt"), "x").unwrap();
        let err = run(&FallbackArgs {
            out: other.clone(),
            ..args.clone()
        })
        .unwrap_err();
        assert!(err.to_string().contains("refusing"), "{err}");
        assert!(other.join("keep.txt").is_file());

        // Over budget: nothing is written.
        let small = tmp.path().join("small");
        let err = run(&FallbackArgs {
            out: small.clone(),
            budget_mb: 0,
            ..args
        })
        .unwrap_err();
        assert!(err.to_string().contains("budget"), "{err}");
        assert!(!small.exists());
    }
}
