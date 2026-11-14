//! The `find_place` model tool.
//!
//! The model calls it with a place name or kind and, optionally, a place to measure
//! from ("hospital" near "Weaverville"). The result lists up to [`RESULTS`] matches
//! with coordinates and straight-line distances, and asks the UI to show the best
//! match on the map ([`ShowPlace`], sent to the UI as a `show_place` event).

use serde::Serialize;
use serde_json::{Value, json};

use crate::Maps;
use crate::gazetteer::{Place, distance_km, is_settlement, rank};

pub const FIND_PLACE: &str = "find_place";
/// Matches returned to the model.
pub const RESULTS: usize = 5;

/// Tell the UI to open the map here. Also saved with the answer (`messages.places`).
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct ShowPlace {
    pub name: String,
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub content: String,
    pub show: Option<ShowPlace>,
}

/// OpenAI `tools` entries for the map.
pub fn definitions() -> Value {
    json!([{
        "type": "function",
        "function": {
            "name": FIND_PLACE,
            "description": "Find a place on the offline map by name or by kind: a town, a peak, a lake, or the nearest hospital, pharmacy, gas station, police station, fire station, shelter, or drinking water. Returns coordinates and straight-line distances, and shows the best match on the map.",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "A place name or kind, for example: Black Mountain, or hospital"
                    },
                    "near": {
                        "type": "string",
                        "description": "Optional town or place to measure distance from, for example: Weaverville"
                    }
                },
                "required": ["query"]
            }
        }
    }])
}

pub fn is_map_tool(name: &str) -> bool {
    normalize(name) == FIND_PLACE
}

fn normalize(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}

/// System prompt section about the map.
pub fn system_prompt(maps: &Maps) -> String {
    let names: Vec<&str> = maps.regions().iter().map(|r| r.name.as_str()).collect();
    format!(
        "You also have an offline map of {}. When the user asks where a place is, or for the nearest hospital, pharmacy, gas station, police or fire station, shelter, or drinking water, call find_place with the place or kind as query and the town as near. Give the name and the straight-line distance from the result, and say distances are straight-line, not by road. Do not invent places or addresses. When a message lists \"Map facts for this spot\", answer only from those facts and the library: say what the facts show, what the library says about it, and what the map does not show. Do not add places, hazards, or conditions the facts do not list.\n",
        if names.is_empty() {
            "the region on this stick".to_string()
        } else {
            names.join(", ")
        }
    )
}

fn arg(args: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .filter_map(|k| args.get(*k))
        .filter_map(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .find(|s| !s.is_empty())
}

fn parse(arguments: &str) -> Value {
    match serde_json::from_str::<Value>(arguments) {
        Ok(Value::String(s)) => json!({ "query": s }),
        Ok(v) => v,
        Err(_) if !arguments.trim().is_empty() => json!({ "query": arguments.trim() }),
        Err(_) => Value::Null,
    }
}

const QUERY_KEYS: &[&str] = &["query", "q", "name", "place", "kind", "what", "search"];
const NEAR_KEYS: &[&str] = &["near", "from", "location", "town", "city", "around"];

/// Split "hospital near Weaverville" when the model put both in `query`.
fn split_near(query: &str) -> (String, Option<String>) {
    let lower = query.to_lowercase();
    for sep in [
        " near ",
        " closest to ",
        " nearest to ",
        " to ",
        " in ",
        " around ",
    ] {
        if let Some(i) = lower.rfind(sep) {
            let (q, n) = (&query[..i], &query[i + sep.len()..]);
            if !q.trim().is_empty() && !n.trim().is_empty() {
                return (q.trim().to_string(), Some(n.trim().to_string()));
            }
        }
    }
    (query.to_string(), None)
}

/// Drop words that do not help a name search ("the nearest hospital" → "hospital").
fn strip_filler(q: &str) -> String {
    const FILLER: &[&str] = &[
        "the", "a", "an", "nearest", "closest", "near", "me", "nearby", "find", "where", "is",
    ];
    let kept: Vec<&str> = q
        .split_whitespace()
        .filter(|w| !FILLER.contains(&w.to_lowercase().as_str()))
        .collect();
    if kept.is_empty() {
        q.to_string()
    } else {
        kept.join(" ")
    }
}

fn zoom_for(kind: &str) -> f64 {
    match kind {
        "city" => 11.0,
        "town" | "water" => 12.0,
        "village" | "suburb" | "peak" => 13.0,
        _ => 14.0,
    }
}

fn show(p: &Place) -> ShowPlace {
    ShowPlace {
        name: p.name.clone(),
        kind: p.kind.clone(),
        lat: p.lat,
        lon: p.lon,
        zoom: zoom_for(&p.kind),
    }
}

/// The kind as the model sees it. Water labels say what the map knows: it cannot
/// tell whether water is safe to drink.
fn kind_label(kind: &str) -> String {
    match kind {
        "drinking_water" => "drinking water (as mapped)".into(),
        "water_source" => "water source (may not be drinkable)".into(),
        "spring" => "spring (may not be drinkable)".into(),
        other => other.replace('_', " "),
    }
}

/// Run `find_place`. `here` is the user's "I'm here" spot, used when no `near` is given.
pub fn execute(maps: &Maps, arguments: &str, here: Option<(f64, f64)>) -> ToolOutput {
    let args = parse(arguments);
    let Some(raw) = arg(&args, QUERY_KEYS) else {
        return ToolOutput {
            content: "Error: find_place needs a query, for example {\"query\": \"hospital\", \"near\": \"Weaverville\"}.".into(),
            show: None,
        };
    };
    let (q, mut near) = match arg(&args, NEAR_KEYS) {
        Some(n) => (raw.clone(), Some(n)),
        None => split_near(&raw),
    };
    if near
        .as_deref()
        .is_some_and(|n| matches!(n.to_lowercase().as_str(), "me" | "here" | "my location"))
    {
        near = None;
    }
    let q = strip_filler(&q);

    let mut notes = Vec::new();
    let origin: Option<(String, f64, f64)> = match &near {
        Some(n) => match resolve_near(maps, n) {
            Some(p) => Some((p.name.clone(), p.lat, p.lon)),
            None => {
                notes.push(format!(
                    "\"{n}\" is not on the map, so results are not sorted by distance."
                ));
                None
            }
        },
        None => here.map(|(lat, lon)| ("the user's marked spot".to_string(), lat, lon)),
    };

    let candidates = match maps.candidates(&q) {
        Ok(c) => c,
        Err(e) => {
            return ToolOutput {
                content: format!("Error: map search failed: {e}"),
                show: None,
            };
        }
    };
    let results: Vec<(Place, Option<f64>)> = match &origin {
        Some((oname, lat, lon)) => {
            let mut v: Vec<(Place, f64)> = rank(&q, candidates, usize::MAX)
                .into_iter()
                .filter(|p| !(p.name.eq_ignore_ascii_case(oname) && is_settlement(&p.kind)))
                .map(|p| {
                    let d = distance_km(*lat, *lon, p.lat, p.lon);
                    (p, d)
                })
                .collect();
            v.sort_by(|a, b| a.1.total_cmp(&b.1));
            v.into_iter()
                .take(RESULTS)
                .map(|(p, d)| (p, Some(d)))
                .collect()
        }
        None => rank(&q, candidates, RESULTS)
            .into_iter()
            .map(|p| (p, None))
            .collect(),
    };

    if results.is_empty() {
        let mut content = format!(
            "No places named or of kind \"{q}\" on the offline map. Tell the user the map has nothing for this; do not guess a location."
        );
        for n in notes {
            content.push(' ');
            content.push_str(&n);
        }
        return ToolOutput {
            content,
            show: None,
        };
    }

    let mut content = match &origin {
        Some((oname, _, _)) => format!("Places matching \"{q}\", nearest to {oname} first:\n"),
        None => format!("Places matching \"{q}\":\n"),
    };
    for (i, (p, d)) in results.iter().enumerate() {
        content.push_str(&format!(
            "{}. {} ({}) at {:.4}, {:.4}",
            i + 1,
            p.name,
            kind_label(&p.kind),
            p.lat,
            p.lon
        ));
        if let Some(d) = d {
            content.push_str(&format!(
                ", {:.1} km ({:.1} mi) straight-line",
                d,
                d * 0.621371
            ));
        }
        content.push('\n');
    }
    for n in notes {
        content.push_str(&n);
        content.push('\n');
    }
    content.push_str(
        "The app is showing the first result on the map. Distances are straight-line, not by road.",
    );
    ToolOutput {
        show: results.first().map(|(p, _)| show(p)),
        content,
    }
}

/// The settlement (or, failing that, any place) best matching `near`.
fn resolve_near(maps: &Maps, near: &str) -> Option<Place> {
    let hits = maps.candidates(near).ok()?;
    let ranked = rank(near, hits, 50);
    ranked
        .iter()
        .find(|p| is_settlement(&p.kind))
        .or(ranked.first())
        .cloned()
}

/// Short UI label, like `Finding “hospital” near Weaverville on the map`.
pub fn label(arguments: &str) -> String {
    let args = parse(arguments);
    match (arg(&args, QUERY_KEYS), arg(&args, NEAR_KEYS)) {
        (Some(q), Some(n)) => format!("Finding “{}” near {} on the map", trunc(&q), trunc(&n)),
        (Some(q), None) => format!("Finding “{}” on the map", trunc(&q)),
        _ => "Searching the map".into(),
    }
}

fn trunc(s: &str) -> String {
    let t: String = s.chars().take(50).collect();
    if t.len() < s.len() {
        format!("{t}…")
    } else {
        t
    }
}
