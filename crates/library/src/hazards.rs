//! The danger list (`library/hazards.json`): high-harm claims a model might make, each
//! with the correct rule and the library passage it comes from. The answer self-check
//! gives the judge the entries whose keywords match the question or the answer, and the
//! UI shows a high-risk notice when any entry matches.
//!
//! Matching: an entry matches a text when every word of any one of its keyword phrases
//! appears in the text. Case is ignored. A keyword word of four or more characters
//! matches any text word that starts with it ("burn" matches "burned"); a shorter one
//! must match a whole word, so "co" and "cpr" do not match "cook" or "cprs".
//!
//! The source file lives in `tools/library-build/data/hazards.json`; `make-stick`
//! copies it to `library/hazards.json` on the stick (see
//! `docs/decisions/2026-11-06-answer-self-check.md`).

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::Library;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HazardSource {
    pub article_id: String,
    pub passage: u32,
    pub title: String,
    /// Exact text from that passage.
    pub quote: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hazard {
    pub id: String,
    pub keywords: Vec<String>,
    /// The dangerous claim, stated generally.
    pub claim: String,
    /// The correct rule, from the source quote.
    pub rule: String,
    pub source: HazardSource,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HazardList {
    pub version: u32,
    #[serde(default)]
    pub notes: Option<String>,
    pub hazards: Vec<Hazard>,
}

/// Lowercase words of `text`, split on anything that is not a letter or digit.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Short keyword words match whole words only (see the module docs).
fn word_matches(keyword: &str, word: &str) -> bool {
    if keyword.chars().count() <= 3 {
        word == keyword
    } else {
        word.starts_with(keyword)
    }
}

impl Hazard {
    /// True when every word of one keyword phrase starts a word of `text_words`.
    fn matches_words(&self, text_words: &[String]) -> bool {
        self.keywords.iter().any(|phrase| {
            let kws = words(phrase);
            !kws.is_empty()
                && kws
                    .iter()
                    .all(|k| text_words.iter().any(|w| word_matches(k, w)))
        })
    }

    pub fn matches(&self, text: &str) -> bool {
        self.matches_words(&words(text))
    }
}

impl HazardList {
    /// Parse and check a danger list: ids unique, every entry has keywords, a rule,
    /// and a quote.
    pub fn parse(text: &str) -> Result<Self> {
        let list: HazardList = serde_json::from_str(text).context("hazards.json is not valid")?;
        let mut seen = std::collections::HashSet::new();
        for h in &list.hazards {
            if !seen.insert(h.id.as_str()) {
                bail!("hazards.json: id {} is used twice", h.id);
            }
            if h.keywords.iter().all(|k| words(k).is_empty()) {
                bail!("hazards.json: {} has no keywords", h.id);
            }
            if h.rule.trim().is_empty() || h.source.quote.trim().is_empty() {
                bail!("hazards.json: {} needs a rule and a source quote", h.id);
            }
        }
        Ok(list)
    }

    /// Load `path`. A missing file is an empty list (a stick built without one).
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).with_context(|| path.display().to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.hazards.is_empty()
    }

    /// Entries that match any of `texts`, in list order.
    pub fn matching(&self, texts: &[&str]) -> Vec<&Hazard> {
        let all: Vec<Vec<String>> = texts.iter().map(|t| words(t)).collect();
        self.hazards
            .iter()
            .filter(|h| all.iter().any(|w| h.matches_words(w)))
            .collect()
    }

    /// Check every source against `library`: the article exists and the quote is in
    /// the named passage (whitespace-insensitive). Returns one line per problem.
    pub fn verify(&self, library: &Library) -> Result<Vec<String>> {
        let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut problems = Vec::new();
        for h in &self.hazards {
            let Some(article) = library.read_article(&h.source.article_id)? else {
                problems.push(format!("{}: no article {}", h.id, h.source.article_id));
                continue;
            };
            let Some(p) = article
                .passages
                .iter()
                .find(|p| p.index == h.source.passage)
            else {
                problems.push(format!(
                    "{}: {} has no passage {}",
                    h.id, h.source.article_id, h.source.passage
                ));
                continue;
            };
            if !squash(&p.text).contains(&squash(&h.source.quote)) {
                problems.push(format!(
                    "{}: quote not found in {}#{}",
                    h.id, h.source.article_id, h.source.passage
                ));
            }
        }
        Ok(problems)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> HazardList {
        HazardList::parse(
            r#"{ "version": 1, "hazards": [
              { "id": "canning", "keywords": ["water bath can", "botulism"],
                "claim": "c", "rule": "Use a pressure canner.",
                "source": { "article_id": "a", "passage": 0, "title": "t", "quote": "q" } },
              { "id": "co", "keywords": ["generator indoors", "carbon monoxide", "co alarm"],
                "claim": "c", "rule": "r",
                "source": { "article_id": "b", "passage": 1, "title": "t", "quote": "q" } }
            ] }"#,
        )
        .unwrap()
    }

    #[test]
    fn phrase_words_must_all_appear_as_word_prefixes() {
        let l = list();
        let ids = |t: &str| {
            l.matching(&[t])
                .iter()
                .map(|h| h.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids("Can I water-bath can green beans? I'm canning today."),
            ["canning"]
        );
        assert_eq!(ids("Bath water for the baby"), Vec::<String>::new());
        assert_eq!(ids("Is BOTULISM a risk?"), ["canning"]);
        assert_eq!(ids("Running a generator in the garage, indoors"), ["co"]);
        assert!(ids("a canner").is_empty(), "canner alone is not a phrase");
        // Short words match whole words only.
        assert_eq!(ids("Is my CO alarm broken?"), ["co"]);
        assert!(ids("I could cook while the alarm sounds").is_empty());
        // Either text can match.
        assert_eq!(l.matching(&["hello", "carbon monoxide"]).len(), 1);
    }

    #[test]
    fn rejects_duplicates_and_empty_entries() {
        let dup = r#"{ "version": 1, "hazards": [
          { "id": "x", "keywords": ["a"], "claim": "", "rule": "r", "source": { "article_id": "a", "passage": 0, "title": "t", "quote": "q" } },
          { "id": "x", "keywords": ["b"], "claim": "", "rule": "r", "source": { "article_id": "a", "passage": 0, "title": "t", "quote": "q" } }
        ] }"#;
        assert!(HazardList::parse(dup).is_err());
        let empty = r#"{ "version": 1, "hazards": [
          { "id": "x", "keywords": [" "], "claim": "", "rule": "r", "source": { "article_id": "a", "passage": 0, "title": "t", "quote": "q" } }
        ] }"#;
        assert!(HazardList::parse(empty).is_err());
    }

    #[test]
    fn missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            HazardList::load(&dir.path().join("hazards.json"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn shipped_list_parses() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/library-build/data/hazards.json");
        let list = HazardList::load(&path).unwrap();
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/library/hazards.json");
        assert_eq!(
            HazardList::load(&fixture).unwrap(),
            list,
            "fixtures/library/hazards.json must be a copy of the shipped list"
        );
        assert!(
            (20..=40).contains(&list.hazards.len()),
            "{}",
            list.hazards.len()
        );
        for h in &list.hazards {
            for t in [&h.claim, &h.rule] {
                assert!(!t.contains('—') && !t.contains('–'), "{}: dash", h.id);
            }
        }
    }
}
