//! Turn free text from the model or the user into a safe FTS5 MATCH expression.
//!
//! The output only ever contains double-quoted alphanumeric terms, `*`, `OR`, and
//! spaces, so no input can produce an FTS5 syntax error or reach a column filter,
//! `NEAR`, or `NOT`. Terms are joined with `OR` so BM25 ranks passages that match
//! more terms higher. Words of [`PREFIX_MIN`] or more characters also match as a
//! prefix (`"purif"*` finds "purify" and "purification"). Balanced double quotes in
//! the input add the quoted words as an exact phrase on top of the single terms.
//!
//! Synonyms from `data/synonyms.txt` widen the search: "advil" also searches for
//! "ibuprofen", and "green beans" for "snap beans". For ranking, a query is a list
//! of concepts (a word, or a synonym set), and [`Query::coverage`] counts a concept
//! as found when a passage holds any one of its forms. Word forms match through a
//! rough stem (plurals, "-ed", "-ing").

/// Words at least this long also match as a prefix.
pub const PREFIX_MIN: usize = 4;
/// At most this many distinct words are used from one query.
pub const MAX_TERMS: usize = 16;

const STOPWORDS: &[&str] = &[
    "a", "about", "an", "and", "are", "as", "at", "be", "by", "can", "do", "does", "for", "from",
    "how", "i", "if", "in", "is", "it", "me", "my", "of", "on", "or", "should", "so", "that",
    "the", "this", "to", "was", "what", "when", "where", "which", "who", "why", "will", "with",
    "you", "your", // Contractions typed without the apostrophe.
    "dont", "doesnt", "didnt", "isnt", "arent", "wasnt", "cant", "wont", "im", "ive",
];

/// At most this many extra words come from synonyms.
pub const MAX_SYNONYM_TERMS: usize = 16;

const SYNONYMS: &str = include_str!("../data/synonyms.txt");

/// Synonym sets: each set is a list of phrases, each phrase a list of words.
type Sets = Vec<Vec<Vec<String>>>;

fn synonym_sets() -> &'static Sets {
    static SETS: std::sync::OnceLock<Sets> = std::sync::OnceLock::new();
    SETS.get_or_init(|| parse_synonyms(SYNONYMS))
}

/// Parse the synonyms file: one set per line, phrases split by `|`, `#` comments.
pub(crate) fn parse_synonyms(text: &str) -> Sets {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or(""))
        .map(|l| {
            l.split('|')
                .map(|p| tokens(&crate::schema::normalize_text(p)))
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
        })
        .filter(|set| set.len() >= 2)
        .collect()
}

/// A rough stem for matching word forms: strips one ending of "ing", "ed", "es",
/// or "s", then a final "e", so "beans" matches "bean", "collapsed" matches
/// "collapse", and "breathing" matches "breathe". Short words are left alone.
fn stem(w: &str) -> &str {
    let mut s = w;
    for suf in ["ing", "ed", "es", "s"] {
        if s.len() >= suf.len() + 3 && s.ends_with(suf) && !s.ends_with("ss") {
            s = &s[..s.len() - suf.len()];
            break;
        }
    }
    if s.len() >= 4 && s.ends_with('e') {
        s = &s[..s.len() - 1];
    }
    s
}

fn same_word(a: &str, b: &str) -> bool {
    a == b || stem(a) == stem(b)
}

/// A query split into search words and concepts for ranking.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    /// The query's own search words (see [`query_terms`]).
    pub terms: Vec<String>,
    /// Extra single words from synonyms, not already in `terms`.
    pub synonym_terms: Vec<String>,
    /// Multi-word synonyms, searched as exact phrases too.
    pub synonym_phrases: Vec<String>,
    /// Each concept is a list of forms; a form is found when all its words are.
    concepts: Vec<Vec<Vec<String>>>,
}

/// Split a query into search words, synonym words, and concepts.
pub fn analyze(input: &str) -> Query {
    let all = tokens(&crate::schema::normalize_text(input));
    let terms = query_terms(input);
    let mut consumed: Vec<String> = Vec::new();
    let mut concepts: Vec<Vec<Vec<String>>> = Vec::new();
    let mut synonym_terms: Vec<String> = Vec::new();
    let mut synonym_phrases: Vec<String> = Vec::new();
    for set in synonym_sets() {
        let Some(hit) = set.iter().find(|form| contains_run(&all, form)) else {
            continue;
        };
        consumed.extend(hit.iter().cloned());
        let forms: Vec<Vec<String>> = set.iter().map(|f| content_words(f)).collect();
        for form in set.iter().filter(|f| *f != hit) {
            if form.len() >= 2 {
                synonym_phrases.push(form.join(" "));
            }
            for w in content_words(form) {
                let known = terms.iter().chain(&synonym_terms).any(|t| same_word(t, &w));
                if !known && synonym_terms.len() < MAX_SYNONYM_TERMS {
                    synonym_terms.push(w);
                }
            }
        }
        concepts.push(forms);
    }
    for t in &terms {
        if !consumed.iter().any(|c| same_word(c, t)) {
            concepts.push(vec![vec![t.clone()]]);
        }
    }
    synonym_phrases.dedup();
    Query {
        terms,
        synonym_terms,
        synonym_phrases,
        concepts,
    }
}

impl Query {
    /// Share of the query's concepts found in `title` or `text` (0.0 to 1.0).
    pub fn coverage(&self, title: &str, text: &str) -> f64 {
        if self.concepts.is_empty() {
            return 0.0;
        }
        let words: std::collections::HashSet<String> =
            tokens(title).into_iter().chain(tokens(text)).collect();
        let found = self
            .concepts
            .iter()
            .filter(|forms| {
                forms
                    .iter()
                    .any(|form| form.iter().all(|t| word_found(&words, t)))
            })
            .count();
        found as f64 / self.concepts.len() as f64
    }
}

/// Words of a phrase without stopwords (all of them if nothing is left).
fn content_words(form: &[String]) -> Vec<String> {
    let kept: Vec<String> = form
        .iter()
        .filter(|w| !STOPWORDS.contains(&w.as_str()))
        .cloned()
        .collect();
    if kept.is_empty() { form.to_vec() } else { kept }
}

/// `needle` appears as consecutive words in `hay` (plurals match).
fn contains_run(hay: &[String], needle: &[String]) -> bool {
    !needle.is_empty()
        && hay.len() >= needle.len()
        && hay
            .windows(needle.len())
            .any(|w| w.iter().zip(needle).all(|(a, b)| same_word(a, b)))
}

fn word_found(words: &std::collections::HashSet<String>, t: &str) -> bool {
    words.contains(t)
        || words
            .iter()
            .any(|w| same_word(w, t) || (t.chars().count() >= PREFIX_MIN && w.starts_with(t)))
}

/// Build the MATCH expression, or `None` when the input has no searchable words.
pub fn to_match_expression(input: &str) -> Option<String> {
    let parts = match_parts(input);
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" OR "))
    }
}

/// The alternatives of [`to_match_expression`] before they are joined with `OR`:
/// quoted phrases, then each term and its prefix form. Each part is a valid MATCH
/// expression on its own.
pub fn match_parts(input: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();

    // Exact phrases from balanced double quotes (straight or curly).
    let normalized: String = crate::schema::normalize_text(input)
        .chars()
        .map(|c| {
            if matches!(c, '“' | '”' | '„') {
                '"'
            } else {
                c
            }
        })
        .collect();
    let segments: Vec<&str> = normalized.split('"').collect();
    if segments.len() >= 3 {
        // Odd-numbered segments are inside quotes; a trailing unbalanced quote is ignored.
        let closed = if segments.len() % 2 == 1 {
            segments.len()
        } else {
            segments.len() - 1
        };
        for seg in segments.iter().take(closed).skip(1).step_by(2) {
            let words = tokens(seg);
            if words.len() >= 2 {
                parts.push(format!("\"{}\"", words.join(" ")));
            }
        }
    }

    let all = tokens(&normalized);
    let mut terms: Vec<String> = all
        .iter()
        .filter(|w| !STOPWORDS.contains(&w.as_str()))
        .cloned()
        .collect();
    if terms.is_empty() {
        terms = all;
    }
    let mut seen = std::collections::HashSet::new();
    terms.retain(|t| seen.insert(t.clone()));
    terms.truncate(MAX_TERMS);

    let q = analyze(input);
    for p in &q.synonym_phrases {
        parts.push(format!("\"{p}\""));
    }
    for t in terms.iter().chain(&q.synonym_terms) {
        parts.push(format!("\"{t}\""));
        if t.chars().count() >= PREFIX_MIN {
            parts.push(format!("\"{t}\"*"));
        }
    }
    parts
}

/// Lowercased runs of letters and digits. Everything else separates words,
/// matching how the `unicode61` tokenizer splits text.
/// The distinct search words of a query (stopwords dropped unless nothing is left),
/// NFKC-normalized and lowercased, at most [`MAX_TERMS`].
pub fn query_terms(input: &str) -> Vec<String> {
    let all = tokens(&crate::schema::normalize_text(input));
    let mut terms: Vec<String> = all
        .iter()
        .filter(|w| !STOPWORDS.contains(&w.as_str()))
        .cloned()
        .collect();
    if terms.is_empty() {
        terms = all;
    }
    let mut seen = std::collections::HashSet::new();
    terms.retain(|t| seen.insert(t.clone()));
    terms.truncate(MAX_TERMS);
    terms
}

/// Share of `terms` found in `text` (0.0 to 1.0). A term of [`PREFIX_MIN`] or more
/// characters also matches as a word prefix, like the MATCH expression, and word
/// forms match through a rough stem. Synonyms are not used; see [`Query::coverage`].
pub fn coverage(terms: &[String], title: &str, text: &str) -> f64 {
    if terms.is_empty() {
        return 0.0;
    }
    let words: std::collections::HashSet<String> =
        tokens(title).into_iter().chain(tokens(text)).collect();
    let found = terms.iter().filter(|t| word_found(&words, t)).count();
    found as f64 / terms.len() as f64
}

pub(crate) fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .filter(|w| w.chars().count() <= 64)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_counts_terms_and_prefixes() {
        let t = query_terms("How do I purify well water?");
        assert_eq!(t, vec!["purify", "well", "water"]);
        assert_eq!(coverage(&t, "", "Purify the water."), 2.0 / 3.0);
        assert_eq!(coverage(&t, "Wells", "purifying water"), 1.0);
        assert_eq!(coverage(&t, "Well water", "purifying it"), 1.0);
        assert_eq!(coverage(&[], "", "x"), 0.0);
    }

    #[test]
    fn synonyms_file_parses() {
        let sets = synonym_sets();
        assert!(sets.len() >= 20, "{}", sets.len());
        for set in sets {
            assert!(set.len() >= 2, "{set:?}");
            for form in set {
                assert!(form.iter().all(|w| w.chars().all(char::is_alphanumeric)));
            }
        }
        assert_eq!(
            parse_synonyms("# c\nA | b c # note\n\nsolo\n"),
            vec![vec![vec!["a".to_string()], vec!["b".into(), "c".into()]]]
        );
    }

    #[test]
    fn brand_names_add_generic_names() {
        let e = to_match_expression("how much advil can i take").unwrap();
        assert!(e.contains(r#""ibuprofen"*"#), "{e}");
        let e = to_match_expression("Children's Tylenol for a 3 year old").unwrap();
        assert!(e.contains(r#""acetaminophen""#), "{e}");
        let e = to_match_expression("what is CPR").unwrap();
        assert!(e.contains(r#""cardiopulmonary resuscitation""#), "{e}");
        // No synonyms: the expression is unchanged.
        assert_eq!(
            to_match_expression("boil water").unwrap(),
            r#""boil" OR "boil"* OR "water" OR "water"*"#
        );
    }

    #[test]
    fn phrases_and_plurals_match_synonym_sets() {
        let q = analyze("can I can green bean in a water bath canner");
        assert!(
            q.synonym_phrases.contains(&"snap beans".to_string()),
            "{q:?}"
        );
        assert!(q.synonym_terms.contains(&"snap".to_string()), "{q:?}");
        assert!(q.synonym_terms.contains(&"boiling".to_string()), "{q:?}");
        // "Beans, Snap" and "boiling-water canner" cover both concepts.
        let text = "Beans, Snap and Italian. Process in a boiling-water canner? No.";
        assert_eq!(
            analyze("green beans water bath canner").coverage("", text),
            1.0
        );
        assert_eq!(analyze("green beans").coverage("", "Green bean salad"), 1.0);
        assert_eq!(analyze("green beans").coverage("", "Green peppers"), 0.0);
    }

    #[test]
    fn coverage_without_synonyms_counts_words() {
        let q = analyze("purify well water");
        assert_eq!(q.coverage("", "Purify the water."), 2.0 / 3.0);
        assert!(q.synonym_terms.is_empty() && q.synonym_phrases.is_empty());
        assert_eq!(coverage(&["beans".into()], "", "one bean"), 1.0);
        assert_eq!(coverage(&["glass".into()], "", "glas"), 0.0);
        assert_eq!(
            coverage(&["collapsed".into()], "", "if someone collapses"),
            1.0
        );
        assert_eq!(coverage(&["breathing".into()], "", "not breathe"), 1.0);
        assert_eq!(query_terms("i dont know cpr"), vec!["know", "cpr"]);
    }

    #[test]
    fn plain_words_become_or_terms_with_prefixes() {
        assert_eq!(
            to_match_expression("boil water").unwrap(),
            r#""boil" OR "boil"* OR "water" OR "water"*"#
        );
    }

    #[test]
    fn stopwords_drop_unless_nothing_is_left() {
        assert_eq!(
            to_match_expression("how do I purify the water").unwrap(),
            r#""purify" OR "purify"* OR "water" OR "water"*"#
        );
        assert_eq!(
            to_match_expression("what is it").unwrap(),
            r#""what" OR "what"* OR "is" OR "it""#
        );
    }

    #[test]
    fn fts_syntax_is_neutralized() {
        let nasty = [
            r#"title:water"#,
            r#"NEAR(boil water, 2)"#,
            r#"water AND NOT bleach"#,
            r#"^start* "unbalanced"#,
            r#"a OR b) (( ""'"#,
            "{col1 col2} : - + * ^ ' \\ ; DROP TABLE articles; --",
        ];
        for q in nasty {
            if let Some(expr) = to_match_expression(q) {
                for part in expr.split(" OR ") {
                    let inner = part.trim_end_matches('*');
                    assert!(
                        inner.starts_with('"') && inner.ends_with('"'),
                        "{q} -> {expr}"
                    );
                    let body = &inner[1..inner.len() - 1];
                    assert!(
                        body.chars().all(|c| c.is_alphanumeric() || c == ' '),
                        "{q} -> {expr}"
                    );
                }
            }
        }
    }

    #[test]
    fn empty_and_symbol_only_input_gives_none() {
        assert_eq!(to_match_expression(""), None);
        assert_eq!(to_match_expression("  ?!*\"\"() "), None);
    }

    #[test]
    fn quoted_phrase_is_kept() {
        let e = to_match_expression(r#""carbon monoxide" generator"#).unwrap();
        assert!(e.starts_with(r#""carbon monoxide" OR "#), "{e}");
        assert!(e.contains(r#""generator"*"#));
        let curly = to_match_expression("“boil water” now").unwrap();
        assert!(curly.starts_with(r#""boil water" OR "#), "{curly}");
    }

    #[test]
    fn duplicate_words_and_case_collapse() {
        assert_eq!(
            to_match_expression("Water WATER water").unwrap(),
            r#""water" OR "water"*"#
        );
    }

    #[test]
    fn term_count_is_capped() {
        let q = (0..50)
            .map(|i| format!("q{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        let e = to_match_expression(&q).unwrap();
        assert_eq!(e.split(" OR ").count(), MAX_TERMS);
    }
}
