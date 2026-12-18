//! The topic guard: on a few high-risk topics, chat does not let the model write an
//! answer. It shows a fixed answer instead: a line saying why, the call-911 line for
//! emergencies, and the library's own words for each topic, quoted exactly from the
//! danger list (`library/hazards.json`, `guard`). Sources link each quote to its article.
//!
//! The topics and why: `docs/decisions/2026-12-18-topic-guard.md`. Matching is on the
//! question only (`prepstick_library::hazards::HazardList::guard_matches`).

use prepstick_library::hazards::GuardMatch;

/// First line of every guarded answer.
pub const INTRO: &str = "**Prep Stick does not write its own answer on this topic.** A wrong answer here can hurt someone, so this is what the library says, quoted word for word.";
/// Shown when any matched topic is an emergency.
pub const EMERGENCY: &str =
    "**If someone is in danger now, call 911 or your local emergency number.**";
/// A topic with nothing to quote on this stick.
pub const NO_QUOTE: &str = "The library on this stick has no passage on this that Prep Stick can quote. Search the library for it.";
/// Last line.
pub const OUTRO: &str = "Open a source below to read the whole article.";

/// The fixed answer for the matched topics, in Markdown.
pub fn answer_text(matches: &[GuardMatch<'_>]) -> String {
    let mut parts = vec![INTRO.to_string()];
    if matches.iter().any(|m| m.topic.emergency) {
        parts.push(EMERGENCY.to_string());
    }
    let mut quoted: Vec<&str> = Vec::new();
    for m in matches {
        parts.push(format!("**{}**", m.topic.title.trim()));
        // An entry two topics both quote is shown once, under the first.
        let quotes: Vec<_> = m
            .quotes
            .iter()
            .filter(|h| !quoted.contains(&h.id.as_str()))
            .collect();
        if quotes.is_empty() && m.quotes.is_empty() {
            parts.push(NO_QUOTE.to_string());
        }
        for h in quotes {
            quoted.push(&h.id);
            parts.push(format!(
                "> {}\n\nFrom *{}*",
                h.source
                    .quote
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
                h.source.title.trim()
            ));
        }
        if let Some(note) = m.topic.note.as_deref().filter(|n| !n.trim().is_empty()) {
            parts.push(note.trim().to_string());
        }
    }
    parts.push(OUTRO.to_string());
    parts.join("\n\n")
}

/// The passages quoted, in order and without repeats, for the answer's sources.
pub fn quoted_passages(matches: &[GuardMatch<'_>]) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = Vec::new();
    for h in matches.iter().flat_map(|m| m.quotes.iter()) {
        let key = (h.source.article_id.clone(), h.source.passage);
        if !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use prepstick_library::hazards::HazardList;

    fn list() -> HazardList {
        HazardList::parse(
            r#"{ "version": 1, "hazards": [
              { "id": "pressure", "keywords": ["bleeding"], "claim": "c", "rule": "r",
                "source": { "article_id": "army-4", "passage": 31, "title": "Chapter 4",
                            "quote": "apply direct pressure\n immediately" } },
              { "id": "tq", "keywords": ["bleeding"], "claim": "c", "rule": "r",
                "source": { "article_id": "army-4", "passage": 17, "title": "Chapter 4", "quote": "TQ errors" } },
              { "id": "insulin", "keywords": ["insulin"], "claim": "c", "rule": "r",
                "source": { "article_id": "fda", "passage": 1, "title": "FDA insulin", "quote": "28 days" } }
            ],
            "guard": [
              { "id": "bleeding", "title": "Heavy bleeding", "keywords": ["bleeding"], "emergency": true,
                "quotes": ["pressure", "tq", "pressure"], "note": "TQ means tourniquet." },
              { "id": "medicine", "title": "Medicine", "keywords": ["insulin", "tylenol"],
                "matched_quotes": ["insulin"] },
              { "id": "also-bleeding", "title": "Cuts", "keywords": ["bleeding"], "quotes": ["tq"] }
            ] }"#,
        )
        .unwrap()
    }

    #[test]
    fn emergency_answer_quotes_each_passage_once() {
        let l = list();
        let m = l.guard_matches("He is bleeding badly");
        let text = answer_text(&m);
        assert!(text.starts_with(INTRO), "{text}");
        assert!(text.contains(EMERGENCY));
        assert!(text.contains("**Heavy bleeding**"));
        assert!(
            text.contains("> apply direct pressure immediately\n\nFrom *Chapter 4*"),
            "{text}"
        );
        assert!(text.contains("TQ means tourniquet."));
        assert_eq!(text.matches("> TQ errors").count(), 1, "{text}");
        assert!(
            !text.contains(NO_QUOTE),
            "the second topic's quote was shown above: {text}"
        );
        assert!(text.ends_with(OUTRO));
        assert_eq!(
            quoted_passages(&m),
            [("army-4".to_string(), 31), ("army-4".to_string(), 17)]
        );
        for dash in ['—', '–'] {
            assert!(!text.contains(dash));
        }
    }

    #[test]
    fn non_emergency_topic_without_quotes_says_so() {
        let l = list();
        let m = l.guard_matches("how much tylenol");
        let text = answer_text(&m);
        assert!(!text.contains(EMERGENCY), "{text}");
        assert!(text.contains("**Medicine**\n\n".to_string().as_str()));
        assert!(text.contains(NO_QUOTE));
        assert!(quoted_passages(&m).is_empty());
        let m = l.guard_matches("is my insulin ok");
        assert!(answer_text(&m).contains("> 28 days\n\nFrom *FDA insulin*"));
    }
}
