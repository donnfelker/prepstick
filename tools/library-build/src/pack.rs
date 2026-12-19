//! Write fetched articles into a pack folder in the input format documented in
//! `prepstick_library::build` (`pack.toml` plus one markdown file per article).
//!
//! Several fetchers write into one pack folder (Essentials holds manuals, government
//! pages, MedlinePlus, DailyMed, and WikiMed). Each fetcher owns an id prefix and
//! clears only its own files before writing, so fetchers can be re-run one at a time.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use prepstick_library::build::{self, SourceArticle};

/// One article as a fetcher produces it.
#[derive(Debug, Clone)]
pub struct NewArticle {
    /// Slug without the fetcher's prefix; it is added (and made unique) on write.
    pub slug: String,
    pub title: String,
    pub source_url: String,
    pub license: String,
    pub credit: Option<String>,
    pub category: Option<String>,
    /// Search weight. `None` uses the builder default (1.5 for .gov/.mil URLs).
    /// Set it for US government works hosted elsewhere (archive.org, uga.edu).
    pub weight: Option<f64>,
    /// Source file saved with [`PackWriter::save_original`] (`originals/<file>.pdf`).
    pub original: Option<String>,
    pub body: String,
}

pub struct PackWriter {
    dir: PathBuf,
    pack_id: String,
    prefix: String,
    ids: HashSet<String>,
    pub written: usize,
    pub skipped: Vec<(String, String)>,
    pub bytes: u64,
    /// Bytes of originals and pictures written.
    pub file_bytes: u64,
    pub images: usize,
    /// Keep pictures from HTML pages (`fetch --no-images` turns this off).
    pub keep_images: bool,
    /// Pictures not kept: (URL, why).
    pub pictures_refused: Vec<(String, String)>,
}

impl PackWriter {
    /// Open (or create) `dir` as pack `pack_id`, and remove this fetcher's earlier files
    /// (those named `<prefix>-*.md`).
    pub fn open(
        dir: &Path,
        pack_id: &str,
        pack_name: &str,
        date: &str,
        prefix: &str,
    ) -> Result<Self> {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let manifest = dir.join("pack.toml");
        if manifest.is_file() {
            let m = build::parse_pack_toml(&std::fs::read_to_string(&manifest)?)?;
            if m.id != pack_id {
                bail!(
                    "{} is pack {}, not {pack_id}; use another --out folder",
                    dir.display(),
                    m.id
                );
            }
        }
        std::fs::write(
            &manifest,
            format!(
                "# Written by library-build fetch. Sources and licenses: docs/library-sources.md\nid = \"{pack_id}\"\nname = \"{pack_name}\"\ndate = \"{date}\"\n"
            ),
        )?;
        let mine = format!("{prefix}-");
        // Another fetcher whose name starts with this one's ("usda-garden" after
        // "usda") owns its own files.
        let others: Vec<String> = crate::fetch::SOURCES
            .iter()
            .filter(|s| **s != prefix && s.starts_with(&mine))
            .map(|s| format!("{s}-"))
            .collect();
        let is_mine =
            |name: &str| name.starts_with(&mine) && !others.iter().any(|o| name.starts_with(o));
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if is_mine(&name) && name.ends_with(".md") {
                std::fs::remove_file(&p)?;
            }
        }
        // This fetcher's originals and pictures go too.
        for sub in [build::ORIGINALS_DIR, build::IMAGES_DIR] {
            let d = dir.join(sub);
            if !d.is_dir() {
                continue;
            }
            for e in std::fs::read_dir(&d)? {
                let p = e?.path();
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if is_mine(&name) {
                    std::fs::remove_file(&p)?;
                }
            }
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            pack_id: pack_id.to_string(),
            prefix: prefix.to_string(),
            ids: HashSet::new(),
            written: 0,
            skipped: Vec::new(),
            bytes: 0,
            file_bytes: 0,
            images: 0,
            keep_images: true,
            pictures_refused: Vec::new(),
        })
    }

    /// Save a source PDF as `originals/<prefix>-<slug>.pdf`. Returns that relative path
    /// for the article's `original` front matter.
    pub fn save_original(&mut self, slug: &str, bytes: &[u8]) -> Result<String> {
        if !bytes.starts_with(b"%PDF-") {
            bail!("{slug}: the original is not a PDF");
        }
        let rel = format!(
            "{}/{}-{}.pdf",
            build::ORIGINALS_DIR,
            self.prefix,
            slugify(slug, 80)
        );
        self.save_file(&rel, bytes)?;
        Ok(rel)
    }

    /// Save a picture as `images/<prefix>-<sha256 prefix>.<ext>` (the same picture is
    /// stored once). Returns that relative path.
    pub fn save_image(&mut self, bytes: &[u8], ext: &str) -> Result<String> {
        use sha2::Digest;
        let h = hex::encode(sha2::Sha256::digest(bytes));
        let rel = format!("{}/{}-{}.{ext}", build::IMAGES_DIR, self.prefix, &h[..16]);
        if !self.dir.join(&rel).is_file() {
            self.save_file(&rel, bytes)?;
            self.images += 1;
        }
        Ok(rel)
    }

    fn save_file(&mut self, rel: &str, bytes: &[u8]) -> Result<()> {
        if !build::pack_file_ok(rel) {
            bail!("{rel} is not an allowed pack file");
        }
        let path = self.dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("part");
        std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, &path)?;
        self.file_bytes += bytes.len() as u64;
        Ok(())
    }

    /// Validate and write one article. Articles that fail validation (exclusion rules,
    /// missing credit, empty body) are recorded in `skipped`, not written.
    pub fn write(&mut self, a: NewArticle) -> Result<Option<String>> {
        let base = format!("{}-{}", self.prefix, slugify(&a.slug, 100));
        let mut id = base.clone();
        let mut n = 2;
        while !self.ids.insert(id.clone()) {
            id = format!("{base}-{n}");
            n += 1;
        }
        let title = build::clean_title(&one_line(&a.title));
        let src = SourceArticle {
            id: id.clone(),
            title: title.clone(),
            source_url: one_line(&a.source_url),
            license: a.license.clone(),
            credit: a.credit.as_deref().map(one_line),
            pack: Some(self.pack_id.clone()),
            weight: a.weight,
            category: a
                .category
                .as_deref()
                .map(one_line)
                .filter(|c| !c.is_empty()),
            original: a.original.clone(),
            body: a.body.trim().to_string(),
        };
        if let Err(e) = build::validate_article(&src) {
            self.skipped.push((a.source_url, format!("{e:#}")));
            return Ok(None);
        }
        let mut text = String::from("---\n");
        text.push_str(&format!("id: {}\n", src.id));
        text.push_str(&format!("title: {}\n", quote(&src.title)));
        text.push_str(&format!("source_url: {}\n", src.source_url));
        text.push_str(&format!("license: {}\n", src.license));
        if let Some(c) = &src.credit {
            text.push_str(&format!("credit: {}\n", quote(c)));
        }
        if let Some(c) = &src.category {
            text.push_str(&format!("category: {}\n", quote(c)));
        }
        if let Some(w) = src.weight {
            text.push_str(&format!("weight: {w}\n"));
        }
        if let Some(o) = &src.original {
            text.push_str(&format!("original: {o}\n"));
        }
        text.push_str(&format!("pack: {}\n---\n\n", self.pack_id));
        text.push_str(&src.body);
        text.push('\n');
        // Round-trip through the real parser so a bad title can never break the build.
        let parsed = build::parse_article(&text)?;
        if parsed.title != src.title || parsed.id != src.id {
            bail!("front matter did not round-trip for {}", src.id);
        }
        let path = self.dir.join(format!("{id}.md"));
        std::fs::write(&path, &text).with_context(|| format!("writing {}", path.display()))?;
        self.written += 1;
        self.bytes += text.len() as u64;
        Ok(Some(id))
    }

    pub fn report(&self, what: &str) {
        println!(
            "{what}: wrote {} articles ({:.1} MB) to {}",
            self.written,
            self.bytes as f64 / 1e6,
            self.dir.display()
        );
        if self.file_bytes > 0 || !self.pictures_refused.is_empty() {
            println!(
                "{what}: {} pictures kept, {} not kept; originals and pictures {:.1} MB",
                self.images,
                self.pictures_refused.len(),
                self.file_bytes as f64 / 1e6
            );
            let mut why: std::collections::BTreeMap<&str, usize> = Default::default();
            for (_, w) in &self.pictures_refused {
                *why.entry(w.as_str()).or_default() += 1;
            }
            for (w, n) in why.iter().filter(|(_, n)| **n > 1) {
                println!("  pictures not kept, {w}: {n}");
            }
        }
        for (url, why) in self.skipped.iter().take(20) {
            println!("  skipped {url}: {why}");
        }
        if self.skipped.len() > 20 {
            println!("  ... and {} more skipped", self.skipped.len() - 20);
        }
    }
}

/// Quote a front matter value whose surrounding quotes the parser would strip.
fn quote(v: &str) -> String {
    if v.starts_with('"') && v.ends_with('"') {
        format!("\"{v}\"")
    } else {
        v.to_string()
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Lowercase ASCII slug: letters and digits, runs of anything else become one `-`.
pub fn slugify(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let c = fold(c);
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut s = out.trim_matches('-').to_string();
    if s.len() > max {
        s.truncate(max);
        s = s.trim_end_matches('-').to_string();
    }
    if s.is_empty() { "article".into() } else { s }
}

fn fold(c: char) -> char {
    match c {
        'à'..='å' | 'À'..='Å' => 'a',
        'ç' | 'Ç' => 'c',
        'è'..='ë' | 'È'..='Ë' => 'e',
        'ì'..='ï' | 'Ì'..='Ï' => 'i',
        'ñ' | 'Ñ' => 'n',
        'ò'..='ö' | 'ø' | 'Ò'..='Ö' | 'Ø' => 'o',
        'ù'..='ü' | 'Ù'..='Ü' => 'u',
        'ý' | 'ÿ' | 'Ý' => 'y',
        c => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(
            slugify("Water: Storage & Safety!", 100),
            "water-storage-safety"
        );
        assert_eq!(slugify("Ménière's disease", 100), "meniere-s-disease");
        assert_eq!(slugify("???", 100), "article");
        assert_eq!(slugify("abc def ghi", 6), "abc-de");
    }

    #[test]
    fn writes_valid_articles_and_skips_excluded() {
        let dir = tempfile::tempdir().unwrap();
        let mut w =
            PackWriter::open(dir.path(), "essentials", "Essentials", "2026-11-05", "t").unwrap();
        let a = NewArticle {
            slug: "Water".into(),
            title: "\"Water\"".into(),
            source_url: "https://www.ready.gov/water".into(),
            license: "public-domain".into(),
            credit: None,
            category: Some("Water".into()),
            weight: Some(1.5),
            original: None,
            body: "# Water\n\nStore water.".into(),
        };
        assert_eq!(w.write(a.clone()).unwrap().as_deref(), Some("t-water"));
        assert_eq!(w.write(a.clone()).unwrap().as_deref(), Some("t-water-2"));
        let mut bad = a.clone();
        bad.source_url = "https://www.wikihow.com/Purify-Water".into();
        assert_eq!(w.write(bad).unwrap(), None);
        assert_eq!(w.skipped.len(), 1);
        let pack = build::load_pack(dir.path()).unwrap();
        assert_eq!(pack.articles.len(), 2);
        // Quote marks around the whole title are dropped (`build::clean_title`).
        assert_eq!(pack.articles[0].1.title, "Water");
        assert_eq!(pack.articles[0].1.category.as_deref(), Some("Water"));
        assert_eq!(pack.articles[0].1.weight, Some(1.5));
        // Re-opening clears only this prefix.
        std::fs::write(dir.path().join("other-x.md"), "x").unwrap();
        PackWriter::open(dir.path(), "essentials", "Essentials", "2026-11-05", "t").unwrap();
        assert!(!dir.path().join("t-water.md").exists());
        assert!(dir.path().join("other-x.md").exists());
    }
}
