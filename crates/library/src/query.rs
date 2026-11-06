//! Turn free text from the model or the user into a safe FTS5 MATCH expression.
//!
//! The output only ever contains double-quoted alphanumeric terms, `*`, `OR`, and
//! spaces, so no input can produce an FTS5 syntax error or reach a column filter,
//! `NEAR`, or `NOT`. Terms are joined with `OR` so BM25 ranks passages that match
//! more terms higher. Words of [`PREFIX_MIN`] or more characters also match as a
//! prefix (`"purif"*` finds "purify" and "purification"). Balanced double quotes in
//! the input add the quoted words as an exact phrase on top of the single terms.

/// Words at least this long also match as a prefix.
pub const PREFIX_MIN: usize = 4;
/// At most this many distinct words are used from one query.
pub const MAX_TERMS: usize = 16;

const STOPWORDS: &[&str] = &[
    "a", "about", "an", "and", "are", "as", "at", "be", "by", "can", "do", "does", "for", "from",
    "how", "i", "if", "in", "is", "it", "me", "my", "of", "on", "or", "should", "so", "that",
    "the", "this", "to", "was", "what", "when", "where", "which", "who", "why", "will", "with",
    "you", "your",
];

/// Build the MATCH expression, or `None` when the input has no searchable words.
pub fn to_match_expression(input: &str) -> Option<String> {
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

    for t in &terms {
        parts.push(format!("\"{t}\""));
        if t.chars().count() >= PREFIX_MIN {
            parts.push(format!("\"{t}\"*"));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" OR "))
    }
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
/// characters also matches as a word prefix, like the MATCH expression.
pub fn coverage(terms: &[String], title: &str, text: &str) -> f64 {
    if terms.is_empty() {
        return 0.0;
    }
    let words: std::collections::HashSet<String> =
        tokens(title).into_iter().chain(tokens(text)).collect();
    let found = terms
        .iter()
        .filter(|t| {
            words.contains(t.as_str())
                || (t.chars().count() >= PREFIX_MIN
                    && words.iter().any(|w| w.starts_with(t.as_str())))
        })
        .count();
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
