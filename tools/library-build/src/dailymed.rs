//! FDA drug labels for a fixed list of common drugs (`data/common-drugs.txt`), from
//! the openFDA drug label API (<https://open.fda.gov/apis/drug/label/>), which serves
//! the same SPL labels DailyMed shows. Each article links to the label's DailyMed
//! page by set id. Only the sections a person needs in an emergency are kept.

use anyhow::{Context, Result};
use serde_json::Value;

use crate::http::Http;
use crate::pack::{NewArticle, PackWriter};

pub const DRUG_LIST: &str = include_str!("../data/common-drugs.txt");
pub const CREDIT: &str = "U.S. Food and Drug Administration drug label, via openFDA and DailyMed (National Library of Medicine)";
const API: &str = "https://api.fda.gov/drug/label.json";
/// Longest section kept, in characters. Prescribing information can run to many
/// pages of tables; the start of each section holds what matters.
const MAX_SECTION: usize = 6000;

/// (openFDA field, heading). Order is the order in the article.
const SECTIONS: &[(&str, &str)] = &[
    ("boxed_warning", "Boxed warning"),
    ("purpose", "Purpose"),
    ("indications_and_usage", "Uses"),
    ("dosage_and_administration", "Dosage and directions"),
    ("dosage_forms_and_strengths", "Dosage forms and strengths"),
    ("contraindications", "Contraindications"),
    ("do_not_use", "Do not use"),
    ("ask_doctor", "Ask a doctor before use"),
    (
        "ask_doctor_or_pharmacist",
        "Ask a doctor or pharmacist before use",
    ),
    ("when_using", "When using this product"),
    ("stop_use", "Stop use and ask a doctor"),
    ("warnings_and_cautions", "Warnings and precautions"),
    ("warnings", "Warnings"),
    ("pregnancy_or_breast_feeding", "Pregnancy or breastfeeding"),
    (
        "keep_out_of_reach_of_children",
        "Keep out of reach of children",
    ),
    ("drug_interactions", "Drug interactions"),
    ("overdosage", "Overdose"),
    ("active_ingredient", "Active ingredient"),
];

pub fn drug_names(list: &str) -> Vec<String> {
    list.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

fn pct(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn query_url(name: &str, product_type: &str) -> String {
    let search = format!(
        "openfda.generic_name.exact:\"{}\" AND openfda.product_type.exact:\"{product_type}\"",
        name.to_uppercase()
    );
    format!(
        "{API}?search={}&sort=effective_time:desc&limit=1",
        pct(&search)
    )
}

fn first_str(v: &Value, path: &[&str]) -> Option<String> {
    let mut cur = v;
    for p in path {
        cur = cur.get(*p)?;
    }
    match cur {
        Value::Array(a) => a.first().and_then(|x| x.as_str()).map(String::from),
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

/// Section text: the label's strings joined, a repeated leading heading removed,
/// and capped at [`MAX_SECTION`] characters on a sentence boundary.
fn section_text(v: &Value) -> Option<String> {
    let parts: Vec<&str> = v.as_array()?.iter().filter_map(|x| x.as_str()).collect();
    let text = parts.join("\n\n");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    if text.chars().count() <= MAX_SECTION {
        return Some(text);
    }
    let cut: String = text.chars().take(MAX_SECTION).collect();
    let end = cut.rfind(". ").map(|i| i + 1).unwrap_or(cut.len());
    Some(format!(
        "{} (Shortened. The full section is on the DailyMed label.)",
        &cut[..end]
    ))
}

/// One label result to (title, markdown, set id).
pub fn label_markdown(label: &Value, generic: &str) -> Option<(String, String, String)> {
    let set_id = label.get("set_id")?.as_str()?.to_string();
    let product = first_str(label, &["openfda", "product_type"]).unwrap_or_default();
    let brand = first_str(label, &["openfda", "brand_name"]);
    let otc = product.contains("OTC");
    let generic_title = title_case(generic);
    let title = format!(
        "{generic_title} ({})",
        if otc {
            "over the counter"
        } else {
            "prescription"
        }
    );
    let mut md = format!("# {title}\n\n");
    if let Some(b) = brand.filter(|b| !b.eq_ignore_ascii_case(generic)) {
        md.push_str(&format!("Label for: {b}. "));
    }
    if let Some(m) = first_str(label, &["openfda", "manufacturer_name"]) {
        md.push_str(&format!("Labeler: {m}. "));
    }
    if let Some(t) = label.get("effective_time").and_then(|t| t.as_str())
        && t.len() == 8
    {
        md.push_str(&format!(
            "Label date: {}-{}-{}.",
            &t[..4],
            &t[4..6],
            &t[6..]
        ));
    }
    md.push_str("\n\n");
    let mut n = 0;
    for (field, heading) in SECTIONS {
        if let Some(text) = label.get(*field).and_then(section_text) {
            md.push_str(&format!("## {heading}\n\n{text}\n\n"));
            n += 1;
        }
    }
    if n == 0 {
        return None;
    }
    Some((title, md, set_id))
}

fn title_case(s: &str) -> String {
    let mut out = String::new();
    let mut up = true;
    for c in s.chars() {
        if up && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.extend(c.to_lowercase());
        }
        if c == ' ' || c == '-' || c == '/' {
            up = true;
        }
    }
    out.replace(" And ", " and ")
}

pub fn fetch(http: &mut Http, w: &mut PackWriter) -> Result<()> {
    for name in drug_names(DRUG_LIST) {
        for (ptype, tag) in [("HUMAN PRESCRIPTION DRUG", "rx"), ("HUMAN OTC DRUG", "otc")] {
            let url = query_url(&name, ptype);
            // openFDA answers 404 when nothing matches; that is not an error here.
            let Ok(text) = http.get_text(&url) else {
                continue;
            };
            let v: Value = serde_json::from_str(&text).with_context(|| format!("parsing {url}"))?;
            let Some(label) = v.get("results").and_then(|r| r.get(0)) else {
                continue;
            };
            let Some((title, body, set_id)) = label_markdown(label, &name) else {
                continue;
            };
            w.write(NewArticle {
                slug: format!("{name}-{tag}"),
                title,
                source_url: format!(
                    "https://dailymed.nlm.nih.gov/dailymed/drugInfo.cfm?setid={set_id}"
                ),
                license: "public-domain".into(),
                credit: Some(CREDIT.into()),
                category: Some("Medicines".into()),
                weight: None,
                original: None,
                body,
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_is_defensible_size() {
        let names = drug_names(DRUG_LIST);
        assert!(names.len() >= 200, "{}", names.len());
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "duplicate names");
        assert!(names.contains(&"ibuprofen".to_string()));
    }

    #[test]
    fn query_is_encoded() {
        let u = query_url("ibuprofen", "HUMAN OTC DRUG");
        assert!(
            u.contains("openfda.generic_name.exact%3A%22IBUPROFEN%22"),
            "{u}"
        );
        assert!(!u.contains(' '));
    }

    #[test]
    fn converts_a_label() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/library/samples/openfda-ibuprofen-otc.json");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
        let (title, md, set_id) = label_markdown(&v["results"][0], "ibuprofen").unwrap();
        assert_eq!(title, "Ibuprofen (over the counter)");
        assert!(!set_id.is_empty());
        assert!(md.contains("## Dosage and directions"), "{md}");
        assert!(md.contains("## Warnings"), "{md}");
        assert!(!md.contains("package_label"), "{md}");
    }

    #[test]
    fn long_sections_are_shortened() {
        let long = Value::Array(vec![Value::String("Word. ".repeat(3000))]);
        let t = section_text(&long).unwrap();
        assert!(t.chars().count() < MAX_SECTION + 100);
        assert!(t.ends_with("DailyMed label.)"));
    }
}
