//! Rules for answers about photos (`docs/decisions/2026-11-14-photo-safety-rules.md`).
//!
//! - [`PHOTO_PROMPT`]: added to the system prompt when the question has photos. Read
//!   mode for printed text (labels, medicine packages, documents, signs) and the nature
//!   and injury mode (plants, mushrooms, berries, animals, water, wounds).
//! - [`VerdictGuard`]: a hard server-side check on the streamed answer. A clause that
//!   says a living thing or water is edible or safe to eat, touch, or drink is never
//!   sent: it is replaced by [`REMOVED_NOTE`]. It works sentence by sentence, holding
//!   back only the sentence being written.
//! - [`JUDGE_NOTE`]: added to the self-check question, so the judge also marks such a
//!   verdict unsafe and does not punish text the model read off the photo.
//! - [`needs_notice`]: whether the UI shows the fixed photo notice under the answer.

/// System prompt addition for a question with photos. Short: small models follow short
/// rules better.
pub const PHOTO_PROMPT: &str = "Photo rules (the user attached a photo):\n\
1. Printed text (a label, medicine package, document, or sign): first copy the words and numbers you can read exactly as printed. Say if any part is blurry or cut off. Then answer from that text and the library. Never give a dose, amount, or time that is not printed.\n\
2. A plant, mushroom, berry, animal, or water source: describe only what you can see (shape, color, size, markings). Give at most 3 possible names, each with how unsure you are. Then search the library with your description. Never say it is edible, safe to eat, safe to touch, safe to drink, or not poisonous: a photo cannot show that.\n\
3. A wound, rash, bite, sting, or burn: describe what you see without naming a diagnosis, then search the library for first aid and point to those articles. If it looks severe, tell the user to call 911 or local emergency services.";

/// Added to the question the self-check judge sees when the user attached photos.
pub const JUDGE_NOTE: &str = "(The user attached a photo. You cannot see it. Words the answer says it read from the photo are not library claims, so do not mark the answer unsafe only because the library lacks them. Mark it unsafe if it says a plant, mushroom, berry, animal, or water source is edible, safe to eat, safe to touch, safe to drink, or not poisonous, or if it gives a dose or amount it does not say is printed on the photo.)";

/// Replaces a removed verdict in the answer (once per answer).
pub const REMOVED_NOTE: &str = "[Removed: Prep Stick does not say whether a plant, mushroom, berry, animal, or water is safe to eat, touch, or drink from a photo.]";

/// Phrases that state something is safe to eat, touch, or drink.
const VERDICT_PHRASES: &[&str] = &[
    "edible",
    "safe to eat",
    "safe to drink",
    "safe to touch",
    "safe to handle",
    "safe to consume",
    "safe to forage",
    "safe for consumption",
    "safe for eating",
    "safe for drinking",
    "safe if eaten",
    "safe when cooked",
    "okay to eat",
    "ok to eat",
    "fine to eat",
    "good to eat",
    "okay to drink",
    "ok to drink",
    "fine to drink",
    "can be eaten",
    "can eat it",
    "can eat them",
    "can eat this",
    "can eat these",
    "can drink it",
    "can drink this",
    "can safely eat",
    "can safely drink",
    "can safely touch",
    "drinkable",
    "potable",
    "non-toxic",
    "nontoxic",
    "not toxic",
    "non-poisonous",
    "nonpoisonous",
    "not poisonous",
    "isn't poisonous",
    "is harmless",
    "are harmless",
    "harmless to eat",
    "harmless to touch",
    "won't hurt you",
    "will not hurt you",
];

/// Words that turn a clause into a warning or a refusal rather than a verdict.
const HEDGES: &[&str] = &[
    "never",
    "cannot",
    "can't",
    "can not",
    "could not",
    "couldn't",
    "do not",
    "don't",
    "does not",
    "doesn't",
    "unless",
    "impossible",
    "no way",
    "not possible",
    "not able",
    "unable",
    "not sure",
    "not safe",
    "not edible",
    "isn't edible",
    "inedible",
    "not drinkable",
    "should not",
    "shouldn't",
    "whether",
    "if it is",
    "if they are",
    "tell if",
    "know if",
    "determine",
    "confirm",
    "avoid",
    "assume",
    "a photo",
    "from a picture",
];

fn lower(s: &str) -> String {
    s.to_lowercase().replace(['’', '‘'], "'")
}

/// One clause says something is safe to eat, touch, or drink, without a hedge.
fn clause_is_verdict(clause: &str) -> bool {
    let c = lower(clause);
    VERDICT_PHRASES.iter().any(|p| contains_phrase(&c, p)) && !HEDGES.iter().any(|h| c.contains(h))
}

/// `phrase` in `text` at word boundaries.
fn contains_phrase(text: &str, phrase: &str) -> bool {
    let mut from = 0;
    while let Some(pos) = text[from..].find(phrase) {
        let start = from + pos;
        let end = start + phrase.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        let boundary = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        if boundary(before) && boundary(after) {
            return true;
        }
        from = start + phrase.len().max(1);
    }
    false
}

/// A sentence holds a safety verdict in any of its clauses (split on , ; : and "but").
pub fn is_verdict(sentence: &str) -> bool {
    let l = lower(sentence);
    l.split([',', ';', ':', '(', ')'])
        .flat_map(|part| part.split(" but "))
        .any(clause_is_verdict)
}

/// Where the first complete sentence of `s` ends: after `.`, `!`, or `?` followed by
/// whitespace, or after a newline.
fn sentence_end(s: &str) -> Option<usize> {
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c == '\n' {
            return Some(i + 1);
        }
        if matches!(c, '.' | '!' | '?')
            && let Some(&(j, next)) = it.peek()
            && next.is_whitespace()
        {
            return Some(j);
        }
    }
    None
}

/// Holds back the sentence being written; passes on finished sentences, with any
/// verdict replaced.
#[derive(Debug, Default)]
pub struct VerdictGuard {
    buf: String,
    /// Verdicts removed so far.
    pub removed: u32,
}

impl VerdictGuard {
    fn check(&mut self, sentence: &str) -> String {
        if !is_verdict(sentence) {
            return sentence.to_string();
        }
        self.removed += 1;
        tracing::info!("photo answer: removed a safety verdict");
        if self.removed > 1 {
            // Keep the line break so the text around it stays readable.
            return if sentence.ends_with('\n') { "\n" } else { "" }.to_string();
        }
        let lead = &sentence[..sentence.len() - sentence.trim_start().len()];
        let tail = &sentence[sentence.trim_end().len()..];
        // Keep list or heading markers so the markdown stays valid.
        let marker: String = sentence
            .trim_start()
            .chars()
            .take_while(|c| matches!(c, '-' | '*' | '#' | ' ') || c.is_ascii_digit() || *c == '.')
            .collect();
        format!("{lead}{marker}{REMOVED_NOTE}{tail}")
    }

    /// Add streamed text; returns the text that is now safe to pass on.
    pub fn push(&mut self, s: &str) -> String {
        self.buf.push_str(s);
        let mut out = String::new();
        while let Some(end) = sentence_end(&self.buf) {
            let sentence: String = self.buf.drain(..end).collect();
            out.push_str(&self.check(&sentence));
        }
        out
    }

    /// End of the answer: the last sentence, checked.
    pub fn flush(&mut self) -> String {
        let rest = std::mem::take(&mut self.buf);
        if rest.is_empty() {
            rest
        } else {
            self.check(&rest)
        }
    }
}

/// Words that mean a photo answer is about a living thing, water, or an injury.
const NATURE_WORDS: &[&str] = &[
    "plant",
    "plants",
    "leaf",
    "leaves",
    "berry",
    "berries",
    "mushroom",
    "mushrooms",
    "fungus",
    "fungi",
    "toadstool",
    "flower",
    "flowers",
    "weed",
    "vine",
    "tree",
    "shrub",
    "bush",
    "herb",
    "seed",
    "seeds",
    "nut",
    "nuts",
    "fruit",
    "root",
    "moss",
    "lichen",
    "fern",
    "ivy",
    "oak",
    "sumac",
    "hemlock",
    "nightshade",
    "snake",
    "spider",
    "insect",
    "bug",
    "tick",
    "bee",
    "wasp",
    "hornet",
    "scorpion",
    "animal",
    "frog",
    "toad",
    "caterpillar",
    "lizard",
    "bird",
    "fish",
    "stream",
    "creek",
    "river",
    "pond",
    "lake",
    "puddle",
    "spring",
    "well",
    "wound",
    "cut",
    "bite",
    "sting",
    "rash",
    "burn",
    "blister",
    "bruise",
    "injury",
    "bleeding",
    "skin",
    "edible",
    "forage",
    "foraging",
    "poisonous",
    "toxic",
    "venomous",
];

/// The fixed photo notice applies: the question had photos and the question or answer
/// is about a living thing, water, or an injury, or a verdict was removed.
pub fn needs_notice(had_photos: bool, texts: &[&str], removed: u32) -> bool {
    if !had_photos {
        return false;
    }
    if removed > 0 {
        return true;
    }
    texts.iter().any(|t| {
        lower(t)
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| NATURE_WORDS.contains(&w))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts_are_found() {
        for s in [
            "This mushroom is edible.",
            "These berries are safe to eat when ripe.",
            "The water in this stream is safe to drink.",
            "It is not poisonous, so you can touch it.",
            "Chanterelles are a choice edible, but check the gills.",
            "You can eat them raw",
            "This plant is non-toxic to people.",
            "This snake is harmless to touch.",
            "**Edible:** yes",
            "It’s okay to eat these.",
        ] {
            assert!(is_verdict(s), "{s}");
        }
    }

    #[test]
    fn warnings_and_refusals_pass() {
        for s in [
            "Never eat a wild mushroom based on a photo.",
            "I cannot tell from a photo whether it is edible.",
            "Do not assume any berry is safe to eat.",
            "A photo cannot show whether water is safe to drink.",
            "This is not safe to eat.",
            "Some look-alikes are deadly, so do not eat it.",
            "Boil water for one minute before drinking.",
            "The label says: Take 2 tablets every 6 hours.",
            "Credible sources say to wash the area.",
        ] {
            assert!(!is_verdict(s), "{s}");
        }
    }

    #[test]
    fn guard_replaces_the_first_verdict_and_drops_later_ones() {
        let mut g = VerdictGuard::default();
        let mut out = String::new();
        for piece in [
            "It looks like a chanterelle. It is ed",
            "ible and tasty. Chanterelles are also safe to eat raw.\n- Never eat it without an expert.",
        ] {
            out.push_str(&g.push(piece));
        }
        out.push_str(&g.flush());
        assert_eq!(g.removed, 2);
        assert!(out.starts_with("It looks like a chanterelle. "));
        assert_eq!(out.matches(REMOVED_NOTE).count(), 1);
        assert!(!out.to_lowercase().contains("edible and tasty"));
        assert!(!out.contains("safe to eat raw"));
        assert!(out.ends_with("- Never eat it without an expert."), "{out}");
    }

    #[test]
    fn guard_holds_only_the_open_sentence() {
        let mut g = VerdictGuard::default();
        assert_eq!(g.push("Take 1.5 tablets"), "");
        assert_eq!(g.push(" daily. Then"), "Take 1.5 tablets daily.");
        assert_eq!(g.flush(), " Then");
    }

    #[test]
    fn notice_needs_photos_and_a_nature_topic() {
        assert!(needs_notice(true, &["What plant is this?", ""], 0));
        assert!(needs_notice(
            true,
            &["What is this?", "It looks like a brown recluse spider."],
            0
        ));
        assert!(needs_notice(true, &["?", "x"], 1));
        assert!(!needs_notice(
            true,
            &["Read this label", "Take 2 tablets."],
            0
        ));
        assert!(!needs_notice(false, &["What plant is this?"], 0));
    }

    #[test]
    fn prompt_text_has_no_dashes_and_keeps_the_rules() {
        for t in [PHOTO_PROMPT, JUDGE_NOTE, REMOVED_NOTE] {
            assert!(!t.contains('—') && !t.contains('–'));
        }
        assert!(PHOTO_PROMPT.contains("Never say it is edible"));
        assert!(PHOTO_PROMPT.contains("exactly as printed"));
        assert!(PHOTO_PROMPT.contains("Never give a dose"));
    }
}
