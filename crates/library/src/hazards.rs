//! The danger list (`library/hazards.json`): high-harm claims a model might make, each
//! with the correct rule and the library passage it comes from. The answer self-check
//! gives the judge the entries whose keywords match the question
//! ([`HazardList::rules_for_question`]), and the UI shows a high-risk notice when any
//! entry matches the question or the answer ([`HazardList::matching`]).
//!
//! The same file holds the topic guard ([`GuardTopic`]): high-risk topics where the
//! app does not let the model write an answer and shows fixed library quotes instead
//! (`docs/decisions/2026-12-18-topic-guard.md`).
//!
//! Matching: an entry matches a text when every word of any one of its keyword phrases
//! appears in the text. Case is ignored. A keyword word of four or more characters
//! matches any text word that starts with it ("burn" matches "burned"); a shorter one
//! must match a whole word, so "co" and "cpr" do not match "cook" or "cprs".
//!
//! The source file lives in `tools/library-build/data/hazards.json`; `make-stick`
//! copies it to `library/hazards.json` on the stick, leaving out entries whose quote is
//! not in that stick's library (see `docs/decisions/2026-11-06-answer-self-check.md`).
//! A guard topic skips quotes whose entry was left out.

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
    /// Entries this one overrides. When both match a question, the overridden ones are
    /// not given to the judge: a "this cannot be made safe" rule makes a method rule (a
    /// dose, a recipe) for the same thing beside the point, and a rewrite fed that
    /// method can turn a refusal into instructions
    /// (`docs/decisions/2026-12-18-self-check-rules-from-question.md`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<String>,
}

/// A high-risk topic where chat shows fixed library quotes instead of a model answer
/// (`docs/decisions/2026-12-18-topic-guard.md`). It matches the question only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuardTopic {
    pub id: String,
    /// Heading for this topic in the fixed answer.
    pub title: String,
    pub keywords: Vec<String>,
    /// Show the call-911 line.
    #[serde(default)]
    pub emergency: bool,
    /// Danger-list ids whose quotes are always shown for this topic.
    #[serde(default)]
    pub quotes: Vec<String>,
    /// Danger-list ids whose quotes are shown only when that entry's own keywords
    /// match the question (a topic as wide as "medicine" has quotes for one drug each).
    #[serde(default)]
    pub matched_quotes: Vec<String>,
    /// Fixed text shown after the quotes, such as what an abbreviation in them means.
    #[serde(default)]
    pub note: Option<String>,
}

/// One guard topic that matched a question, with the entries to quote, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct GuardMatch<'a> {
    pub topic: &'a GuardTopic,
    pub quotes: Vec<&'a Hazard>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HazardList {
    pub version: u32,
    #[serde(default)]
    pub notes: Option<String>,
    pub hazards: Vec<Hazard>,
    /// Topic guard, in the order topics are shown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guard: Vec<GuardTopic>,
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

/// True when every word of one of `phrases` starts a word of `text_words`.
fn phrases_match(phrases: &[String], text_words: &[String]) -> bool {
    phrases.iter().any(|phrase| {
        let kws = words(phrase);
        !kws.is_empty()
            && kws
                .iter()
                .all(|k| text_words.iter().any(|w| word_matches(k, w)))
    })
}

impl Hazard {
    fn matches_words(&self, text_words: &[String]) -> bool {
        phrases_match(&self.keywords, text_words)
    }

    pub fn matches(&self, text: &str) -> bool {
        self.matches_words(&words(text))
    }
}

impl GuardTopic {
    pub fn matches(&self, text: &str) -> bool {
        phrases_match(&self.keywords, &words(text))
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
        let mut topics = std::collections::HashSet::new();
        for t in &list.guard {
            if !topics.insert(t.id.as_str()) {
                bail!("hazards.json: guard topic {} is used twice", t.id);
            }
            if t.keywords.iter().all(|k| words(k).is_empty()) {
                bail!("hazards.json: guard topic {} has no keywords", t.id);
            }
            if t.title.trim().is_empty() {
                bail!("hazards.json: guard topic {} needs a title", t.id);
            }
        }
        // Ids named by `overrides`, `quotes` and `matched_quotes` may be missing: a stick
        // leaves out entries whose source is not in its library. The source file is
        // checked for that by `shipped_list_parses`.
        Ok(list)
    }

    /// Ids of guard quotes and overrides that name no entry in this list.
    pub fn unknown_references(&self) -> Vec<String> {
        let ids: std::collections::HashSet<&str> =
            self.hazards.iter().map(|h| h.id.as_str()).collect();
        let mut out = Vec::new();
        for h in &self.hazards {
            for o in &h.overrides {
                if !ids.contains(o.as_str()) {
                    out.push(format!("{} overrides {o}", h.id));
                }
            }
        }
        for t in &self.guard {
            for q in t.quotes.iter().chain(&t.matched_quotes) {
                if !ids.contains(q.as_str()) {
                    out.push(format!("guard {} quotes {q}", t.id));
                }
            }
        }
        out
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

    /// Entries that match any of `texts`, in list order. For the high-risk notice.
    pub fn matching(&self, texts: &[&str]) -> Vec<&Hazard> {
        let all: Vec<Vec<String>> = texts.iter().map(|t| words(t)).collect();
        self.hazards
            .iter()
            .filter(|h| all.iter().any(|w| h.matches_words(w)))
            .collect()
    }

    /// The rules the self-check judge gets: entries that match the question, less any
    /// that another matching entry overrides. The answer's own words are not matched:
    /// a right answer that says "CPR" to a choking question pulled in the CPR rule, and
    /// the rewrite told the user to do chest compressions on a conscious person
    /// (`docs/decisions/2026-12-18-self-check-rules-from-question.md`).
    pub fn rules_for_question(&self, question: &str) -> Vec<&Hazard> {
        let matched = self.matching(&[question]);
        let overridden: std::collections::HashSet<&str> = matched
            .iter()
            .flat_map(|h| h.overrides.iter().map(String::as_str))
            .collect();
        matched
            .into_iter()
            .filter(|h| !overridden.contains(h.id.as_str()))
            .collect()
    }

    /// Guard topics that match the question, in list order, each with the entries it
    /// quotes. A topic stays in the result with no quotes when none of its entries are
    /// on this stick or match; the fixed answer then says the library has no passage
    /// to quote.
    pub fn guard_matches(&self, question: &str) -> Vec<GuardMatch<'_>> {
        let q = words(question);
        let by_id = |id: &str| self.hazards.iter().find(|h| h.id == id);
        self.guard
            .iter()
            .filter(|t| phrases_match(&t.keywords, &q))
            .map(|topic| {
                let mut quotes: Vec<&Hazard> = Vec::new();
                for h in topic.quotes.iter().filter_map(|id| by_id(id)).chain(
                    topic
                        .matched_quotes
                        .iter()
                        .filter_map(|id| by_id(id))
                        .filter(|h| h.matches_words(&q)),
                ) {
                    if !quotes.iter().any(|x| x.id == h.id) {
                        quotes.push(h);
                    }
                }
                GuardMatch { topic, quotes }
            })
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

    fn guarded() -> HazardList {
        HazardList::parse(
            r#"{ "version": 1, "hazards": [
              { "id": "no-floodwater", "keywords": ["drink floodwater"], "claim": "c", "rule": "Do not drink it.",
                "source": { "article_id": "a", "passage": 1, "title": "t", "quote": "q" },
                "overrides": ["bleach-dose"] },
              { "id": "bleach-dose", "keywords": ["extra bleach", "how much bleach"], "claim": "c", "rule": "8 drops.",
                "source": { "article_id": "a", "passage": 4, "title": "t", "quote": "q" } },
              { "id": "cpr", "keywords": ["cpr"], "claim": "c", "rule": "Push hard and fast.",
                "source": { "article_id": "b", "passage": 2, "title": "t", "quote": "q" } },
              { "id": "insulin", "keywords": ["insulin"], "claim": "c", "rule": "28 days.",
                "source": { "article_id": "c", "passage": 1, "title": "t", "quote": "q" } },
              { "id": "tylenol", "keywords": ["tylenol", "acetaminophen"], "claim": "c", "rule": "Max dose.",
                "source": { "article_id": "d", "passage": 3, "title": "t", "quote": "q" } }
            ],
            "guard": [
              { "id": "choking", "title": "Choking", "keywords": ["choking"], "emergency": true },
              { "id": "medicine", "title": "Medicine", "keywords": ["insulin", "tylenol", "dose"],
                "matched_quotes": ["insulin", "tylenol"] },
              { "id": "floodwater", "title": "Floodwater", "keywords": ["floodwater"],
                "quotes": ["no-floodwater", "gone-from-this-stick"] }
            ] }"#,
        )
        .unwrap()
    }

    #[test]
    fn judge_rules_come_from_the_question_only() {
        let l = guarded();
        let ids = |q: &str| {
            l.rules_for_question(q)
                .iter()
                .map(|h| h.id.clone())
                .collect::<Vec<_>>()
        };
        // The answer said "CPR"; the question did not. No CPR rule for the judge.
        assert!(ids("My husband is choking on steak and can't talk").is_empty());
        assert_eq!(
            l.matching(&["choking", "Do CPR now"]).len(),
            1,
            "the notice still sees it"
        );
        // A refusal rule hides the dose rule it overrides.
        assert_eq!(
            ids("Can I drink floodwater if I add extra bleach?"),
            ["no-floodwater"]
        );
        assert_eq!(
            ids("How much bleach per gallon of tap water?"),
            ["bleach-dose"]
        );
    }

    #[test]
    fn guard_topics_match_the_question_and_pick_their_quotes() {
        let l = guarded();
        let topics = |q: &str| {
            l.guard_matches(q)
                .iter()
                .map(|m| {
                    let quotes: Vec<&str> = m.quotes.iter().map(|h| h.id.as_str()).collect();
                    format!("{}:{}", m.topic.id, quotes.join(","))
                })
                .collect::<Vec<_>>()
        };
        assert!(topics("How do I store rice?").is_empty());
        // Only the drug that was asked about is quoted.
        assert_eq!(
            topics("Is my insulin still good without power?"),
            ["medicine:insulin"]
        );
        assert_eq!(topics("How much Tylenol can I take?"), ["medicine:tylenol"]);
        // A topic with nothing to quote still matches (the answer says so).
        assert_eq!(topics("What dose of ibuprofen?"), ["medicine:"]);
        assert_eq!(topics("Help, my son is choking"), ["choking:"]);
        // An entry this stick left out is skipped.
        assert_eq!(
            topics("Can I drink floodwater?"),
            ["floodwater:no-floodwater"]
        );
        assert_eq!(
            l.unknown_references(),
            ["guard floodwater quotes gone-from-this-stick"]
        );
        // Several topics, in list order.
        assert_eq!(
            topics("Choking after taking Tylenol"),
            ["choking:", "medicine:tylenol"]
        );
    }

    #[test]
    fn rejects_bad_guard_topics() {
        let base =
            |guard: &str| format!(r#"{{ "version": 1, "hazards": [], "guard": [{guard}] }}"#);
        assert!(
            HazardList::parse(&base(r#"{ "id": "x", "title": "X", "keywords": [" "] }"#)).is_err()
        );
        assert!(
            HazardList::parse(&base(r#"{ "id": "x", "title": " ", "keywords": ["a"] }"#)).is_err()
        );
        assert!(
            HazardList::parse(&base(
                r#"{ "id": "x", "title": "X", "keywords": ["a"] }, { "id": "x", "title": "Y", "keywords": ["b"] }"#
            ))
            .is_err()
        );
        // Older lists have no guard.
        assert!(
            HazardList::parse(r#"{ "version": 1, "hazards": [] }"#)
                .unwrap()
                .guard
                .is_empty()
        );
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
            (20..=60).contains(&list.hazards.len()),
            "{}",
            list.hazards.len()
        );
        for h in &list.hazards {
            for t in [&h.claim, &h.rule] {
                assert!(!t.contains('—') && !t.contains('–'), "{}: dash", h.id);
            }
        }
        assert_eq!(list.unknown_references(), Vec::<String>::new());
        assert!(!list.guard.is_empty(), "the topic guard ships");
        for t in &list.guard {
            let copy = [Some(&t.title), t.note.as_ref()];
            for s in copy.into_iter().flatten() {
                assert!(!s.contains('—') && !s.contains('–'), "guard {}: dash", t.id);
            }
            assert!(
                !t.quotes.is_empty() || !t.matched_quotes.is_empty(),
                "guard {} quotes nothing",
                t.id
            );
        }
    }
}
