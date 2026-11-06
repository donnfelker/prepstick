//! Library browse index (docs/api.md "Library browse"): packs, categories, and
//! articles A to Z, plus the user's documents, without typing a search.
//!
//! The types here are the server's own, so the HTTP shape stays fixed even if the
//! library crate's structs change. [`crate::RealLibrary`] converts. User documents
//! (`pack=documents`) are listed by the server from `list_documents`, since there are
//! only ever a few hundred of them.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use prepstick_library::DocumentInfo;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::lib_call;
use crate::error::{ApiError, ApiQuery, ApiResult};
use crate::state::AppState;

/// `pack=documents` in browse requests means the user's own files.
pub const DOCUMENTS_PACK: &str = "documents";
/// Category name for articles without one.
pub const OTHER_CATEGORY: &str = "Other";
pub const DEFAULT_LIMIT: u64 = 100;
pub const MAX_LIMIT: u64 = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowseCategory {
    pub pack: String,
    pub name: String,
    pub article_count: u64,
}

/// Filters for one page of the A to Z list. All optional.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BrowseQuery {
    pub pack: Option<String>,
    pub category: Option<String>,
    /// "A" to "Z", or "#" for titles that do not start with a letter.
    pub letter: Option<String>,
    pub title_prefix: Option<String>,
    pub offset: u64,
    pub limit: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowseArticle {
    pub id: String,
    pub title: String,
    pub pack: Option<String>,
    pub category: Option<String>,
    pub source_url: Option<String>,
    pub license: Option<String>,
    pub credit: Option<String>,
    /// "library" or "documents".
    pub origin: String,
    pub passage_count: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BrowsePage {
    pub total: u64,
    pub articles: Vec<BrowseArticle>,
}

type S = State<Arc<AppState>>;

/// `GET /api/library/browse`
pub async fn browse(State(state): S) -> ApiResult<Json<Value>> {
    let (packs, cats, docs) = lib_call(&state, |l| {
        Ok((l.packs()?, l.categories(None)?, l.list_documents()?.len()))
    })
    .await?;
    let mut by_pack: BTreeMap<String, Vec<BrowseCategory>> = BTreeMap::new();
    for c in cats {
        by_pack.entry(c.pack.clone()).or_default().push(c);
    }
    let packs: Vec<Value> = packs
        .into_iter()
        .map(|p| {
            let mut cats = by_pack.remove(&p.id).unwrap_or_default();
            // By name, "Other" last.
            cats.sort_by_key(|c| (c.name == OTHER_CATEGORY, c.name.to_lowercase()));
            let cats: Vec<Value> = cats
                .into_iter()
                .map(|c| json!({ "name": c.name, "article_count": c.article_count }))
                .collect();
            json!({
                "id": p.id,
                "name": p.name,
                "date": p.date,
                "article_count": p.article_count,
                "categories": cats,
            })
        })
        .collect();
    Ok(Json(
        json!({ "packs": packs, "documents": { "count": docs } }),
    ))
}

#[derive(Deserialize, Default)]
pub struct ListParams {
    pub pack: Option<String>,
    pub category: Option<String>,
    pub letter: Option<String>,
    pub title: Option<String>,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// "A" to "Z" or "#", from any case. Anything else is a 400.
fn parse_letter(raw: Option<String>) -> ApiResult<Option<String>> {
    let Some(l) = non_empty(raw) else {
        return Ok(None);
    };
    let up = l.to_ascii_uppercase();
    let ok = up == "#" || (up.len() == 1 && up.as_bytes()[0].is_ascii_uppercase());
    if ok {
        Ok(Some(up))
    } else {
        Err(ApiError::bad_request("letter must be A to Z or #."))
    }
}

/// `GET /api/library/browse/articles`
pub async fn articles(
    State(state): S,
    ApiQuery(p): ApiQuery<ListParams>,
) -> ApiResult<Json<Value>> {
    let q = BrowseQuery {
        pack: non_empty(p.pack),
        category: non_empty(p.category),
        letter: parse_letter(p.letter)?,
        title_prefix: non_empty(p.title),
        offset: p.offset.unwrap_or(0),
        limit: p.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT),
    };
    let offset = q.offset;
    let page = lib_call(&state, move |l| l.list_articles(&q)).await?;
    Ok(Json(json!({
        "total": page.total,
        "offset": offset,
        "articles": page.articles,
    })))
}

#[derive(Deserialize, Default)]
pub struct LetterParams {
    pub pack: Option<String>,
    pub category: Option<String>,
}

/// `GET /api/library/browse/letters`
pub async fn letters(
    State(state): S,
    ApiQuery(p): ApiQuery<LetterParams>,
) -> ApiResult<Json<BTreeMap<String, u64>>> {
    let pack = non_empty(p.pack);
    let category = non_empty(p.category);
    Ok(Json(
        lib_call(&state, move |l| {
            l.letter_counts(pack.as_deref(), category.as_deref())
        })
        .await?,
    ))
}

/// The A to Z bucket of a title: its first letter or digit, uppercased; "#" unless A to Z.
pub fn letter_of(title: &str) -> String {
    match title.chars().find(|c| c.is_alphanumeric()) {
        Some(c) if c.is_ascii_alphabetic() => c.to_ascii_uppercase().to_string(),
        _ => "#".to_string(),
    }
}

fn document_article(d: &DocumentInfo) -> BrowseArticle {
    BrowseArticle {
        id: d.id.clone(),
        title: d.file_name.clone(),
        pack: None,
        category: None,
        source_url: None,
        license: None,
        credit: None,
        origin: "documents".into(),
        passage_count: d.passage_count,
    }
}

/// One page of the user's documents, sorted by file name (case-insensitive).
pub fn documents_page(docs: &[DocumentInfo], q: &BrowseQuery) -> BrowsePage {
    let prefix = q.title_prefix.as_deref().map(str::to_lowercase);
    let mut all: Vec<&DocumentInfo> = docs
        .iter()
        .filter(|d| {
            q.letter
                .as_deref()
                .is_none_or(|l| letter_of(&d.file_name) == l)
        })
        .filter(|d| {
            prefix
                .as_deref()
                .is_none_or(|p| d.file_name.to_lowercase().starts_with(p))
        })
        .collect();
    all.sort_by_key(|d| (d.file_name.to_lowercase(), d.id.clone()));
    let total = all.len() as u64;
    let articles = all
        .into_iter()
        .skip(q.offset as usize)
        .take(q.limit as usize)
        .map(document_article)
        .collect();
    BrowsePage { total, articles }
}

pub fn document_letters(docs: &[DocumentInfo]) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for d in docs {
        *out.entry(letter_of(&d.file_name)).or_insert(0) += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: &str, name: &str) -> DocumentInfo {
        DocumentInfo {
            id: id.into(),
            file_name: name.into(),
            size_bytes: 1,
            passage_count: 1,
            added_at: String::new(),
        }
    }

    #[test]
    fn letters_and_document_pages() {
        assert_eq!(letter_of("water"), "W");
        assert_eq!(letter_of("  \"Zinc\""), "Z");
        assert_eq!(letter_of("2024 plan"), "#");
        assert_eq!(letter_of("Équipement"), "#");
        let docs = vec![
            doc("doc-1", "water.txt"),
            doc("doc-2", "Fire plan.pdf"),
            doc("doc-3", "wells.md"),
            doc("doc-4", "1st aid.txt"),
        ];
        let q = BrowseQuery {
            limit: 10,
            ..Default::default()
        };
        let page = documents_page(&docs, &q);
        assert_eq!(page.total, 4);
        let names: Vec<_> = page.articles.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(
            names,
            ["1st aid.txt", "Fire plan.pdf", "water.txt", "wells.md"]
        );
        assert_eq!(page.articles[0].origin, "documents");

        let w = documents_page(
            &docs,
            &BrowseQuery {
                letter: Some("W".into()),
                offset: 1,
                limit: 10,
                ..Default::default()
            },
        );
        assert_eq!(w.total, 2);
        assert_eq!(w.articles[0].title, "wells.md");
        let pre = documents_page(
            &docs,
            &BrowseQuery {
                title_prefix: Some("FI".into()),
                limit: 10,
                ..Default::default()
            },
        );
        assert_eq!(pre.total, 1);
        let counts = document_letters(&docs);
        assert_eq!(counts.get("W"), Some(&2));
        assert_eq!(counts.get("#"), Some(&1));
    }

    #[test]
    fn letter_param() {
        assert_eq!(
            parse_letter(Some("b".into())).unwrap().as_deref(),
            Some("B")
        );
        assert_eq!(
            parse_letter(Some("#".into())).unwrap().as_deref(),
            Some("#")
        );
        assert_eq!(parse_letter(Some(" ".into())).unwrap(), None);
        assert!(parse_letter(Some("ab".into())).is_err());
        assert!(parse_letter(Some("1".into())).is_err());
    }
}
