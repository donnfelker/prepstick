//! The map model tools: `find_place` and `get_directions`.
//!
//! `find_place` takes a place name or kind and, optionally, a place to measure
//! from ("hospital" near "Weaverville"). The result lists up to [`RESULTS`] matches
//! with coordinates and straight-line distances, and asks the UI to show the best
//! match on the map ([`ShowPlace`], sent to the UI as a `show_place` event).
//!
//! `get_directions` (only when a road graph is installed) takes a destination
//! name or kind and an optional start; without a start it uses the "I'm here"
//! spot. It routes to the nearest few matches and keeps the quickest, and returns
//! distance, time, and turn-by-turn steps with the closure notice. The UI gets a
//! [`ShowPlace`] with a [`RouteLink`] so the answer links to the route on the map.

use serde::Serialize;
use serde_json::{Value, json};

use crate::Maps;
use crate::gazetteer::{Place, is_settlement};
use crate::roads::{Profile, format_distance, format_duration};

pub const FIND_PLACE: &str = "find_place";
pub const GET_DIRECTIONS: &str = "get_directions";
/// Destinations routed to before picking the quickest.
pub const ROUTE_CANDIDATES: usize = 3;
/// Steps written into the tool result; the map shows them all.
pub const MAX_STEPS: usize = 25;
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
    /// Set by `get_directions`: the UI links to this route instead of the place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<RouteLink>,
}

/// A route the answer can open on the map (`#/map?from=..&to=..&profile=..`).
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct RouteLink {
    /// `[lat, lon]`
    pub from: [f64; 2],
    pub from_name: String,
    pub to: [f64; 2],
    pub profile: Profile,
    pub distance_m: f64,
    pub time_s: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub content: String,
    pub show: Option<ShowPlace>,
}

/// OpenAI `tools` entries for the map. `get_directions` only with a road graph.
pub fn definitions(with_directions: bool) -> Value {
    let mut defs = find_place_definition();
    if with_directions && let Value::Array(a) = &mut defs {
        a.push(json!({
            "type": "function",
            "function": {
                "name": GET_DIRECTIONS,
                "description": "Turn-by-turn directions by road on the offline map, by car or on foot, from the user's \"I'm here\" spot or a named start to a place or the nearest place of a kind (hospital, shelter, pharmacy, gas station, police or fire station, drinking water). Returns distance, travel time, steps with street names, and shows the route on the map. It does not know about closed or damaged roads.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "to": {
                            "type": "string",
                            "description": "Destination: a place name or kind, for example: Mission Hospital, or hospital"
                        },
                        "from": {
                            "type": "string",
                            "description": "Optional start: a town or place on the map. Leave out to start from the user's I'm here spot."
                        },
                        "profile": {
                            "type": "string",
                            "enum": ["car", "foot"],
                            "description": "car (default) or foot"
                        }
                    },
                    "required": ["to"]
                }
            }
        }));
    }
    defs
}

fn find_place_definition() -> Value {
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
    let n = normalize(name);
    n == FIND_PLACE || n == GET_DIRECTIONS
}

pub fn is_directions_tool(name: &str) -> bool {
    normalize(name) == GET_DIRECTIONS
}

fn normalize(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace(['-', ' '], "_")
}

/// System prompt section about the map.
pub fn system_prompt(maps: &Maps) -> String {
    let names: Vec<&str> = maps.detailed().map(|r| r.name.as_str()).collect();
    let world = if maps.has_overview() {
        if names.is_empty() {
            "the world that shows towns and main roads only"
        } else {
            ", plus a world map that shows towns and main roads only"
        }
    } else {
        ""
    };
    format!(
        "You also have an offline map of {}{world}. When the user asks where a place is, or for the nearest hospital, pharmacy, gas station, police or fire station, shelter, or drinking water, call find_place with the place or kind as query and the town as near. Give the name and the straight-line distance from the result, and say distances are straight-line, not by road. Do not invent places or addresses. When a message lists \"Map facts for this spot\", answer only from those facts and the library: say what the facts show, what the library says about it, and what the map does not show. Do not add places, hazards, or conditions the facts do not list.\n{}",
        if names.is_empty() {
            if world.is_empty() {
                "the region on this stick".to_string()
            } else {
                String::new()
            }
        } else {
            names.join(", ")
        },
        if maps.has_roads() {
            "When the user asks how to get somewhere, or for directions or a route, call get_directions with the destination as to, the start as from if they name one, and profile foot if they are walking. Give the distance, the time, and the main steps from the result, and always repeat its warning that roads may be closed or damaged after a disaster and the directions do not know it. If the result says there is no start point, ask the user where they are starting from. Do not invent roads or turns. The library has no directions, so do not search it for them, and do not send the user to an online map app.\n"
        } else {
            ""
        }
    )
}

/// Added to the map prompt while the user has an "I'm here" spot set.
pub const HERE_PROMPT: &str = "The user has marked an \"I'm here\" spot on the map, so you know where they are: do not ask where they are starting from. find_place and get_directions start from the spot when you leave near and from out, so leave them out unless the user names another start. For directions to the nearest place of a kind, call get_directions with the kind as to (for example hospital); it finds the nearest one by road.\n";

/// With an "I'm here" spot set, a start (`near` for find_place, `from` for
/// get_directions) the user never named is dropped, so the tool starts from the spot:
/// small models fill it with the map region ("Buncombe County, NC") or a guessed town.
/// A start counts as named when its part before any comma is in `question`.
/// Returns the arguments to use (unchanged when nothing is dropped).
pub fn drop_unasked_start(name: &str, arguments: &str, question: &str) -> String {
    let Value::Object(mut args) = parse(arguments) else {
        return arguments.to_string();
    };
    let keys = if is_directions_tool(name) {
        FROM_KEYS
    } else {
        NEAR_KEYS
    };
    let question = question.to_lowercase();
    let mut dropped = false;
    for k in keys {
        let Some(v) = args.get(*k).and_then(Value::as_str) else {
            continue;
        };
        let v = v.trim();
        let head = v.split(',').next().unwrap_or(v).trim().to_lowercase();
        if is_me(v) || head.is_empty() || !question.contains(&head) {
            args.remove(*k);
            dropped = true;
        }
    }
    if dropped {
        Value::Object(args).to_string()
    } else {
        arguments.to_string()
    }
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
        // The world map has nothing to show closer in.
        zoom: if p.overview {
            zoom_for(&p.kind).min(OVERVIEW_ZOOM)
        } else {
            zoom_for(&p.kind)
        },
        route: None,
    }
}

/// Map zoom for a place from the world overview.
const OVERVIEW_ZOOM: f64 = 10.0;

/// "Paris, Île-de-France, France (city, world map only)" or "Weaverville (town)".
fn place_line(p: &Place) -> String {
    let name = match &p.area {
        Some(a) => format!("{}, {a}", p.name),
        None => p.name.clone(),
    };
    if p.overview {
        format!("{name} ({}, world map only)", kind_label(&p.kind))
    } else {
        format!("{name} ({})", kind_label(&p.kind))
    }
}

/// Added when a result comes from the world overview.
const WORLD_RESULT_NOTE: &str = "Results marked world map only are outside every detailed region on this stick: the world map shows towns and main roads only, with no hospitals, shelters, water sources or flood zones there.";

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
    if let Some((oname, lat, lon)) = &origin
        && maps.has_overview()
        && !maps.in_detail(*lat, *lon, crate::SPOT_OUTSIDE_MARGIN_DEG)
    {
        let mut who = oname.clone();
        if let Some(c) = who.get(..1) {
            who = c.to_uppercase() + &who[1..];
        }
        notes.push(format!(
            "{who} is outside every detailed region on this stick. {} The map has no hospitals, shelters, water sources or flood zones near it, so any listed from a detailed region are far away: give the distance and say so plainly.",
            crate::WORLD_ONLY_NOTICE
        ));
    }

    if let Some((_, lat, lon)) = &origin
        && let Some(r) = maps.sparse_safety_at(*lat, *lon)
    {
        notes.push(format!(
            "{} Say so plainly if you give one.",
            crate::sparse_safety_notice(&r.name)
        ));
    }

    let found = maps.find(
        &q,
        origin.as_ref().map(|(_, lat, lon)| (*lat, *lon)),
        |p| {
            origin
                .as_ref()
                .is_some_and(|(o, _, _)| p.name.eq_ignore_ascii_case(o) && is_settlement(&p.kind))
        },
        RESULTS,
    );
    let results = match found {
        Ok(r) => r,
        Err(e) => {
            return ToolOutput {
                content: format!("Error: map search failed: {e}"),
                show: None,
            };
        }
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
            "{}. {} at {:.4}, {:.4}",
            i + 1,
            place_line(p),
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
    if results.iter().any(|(p, _)| p.overview) {
        content.push_str(WORLD_RESULT_NOTE);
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
    let ranked: Vec<Place> = maps
        .find(near, None, |_| false, 50)
        .ok()?
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    ranked
        .iter()
        .find(|p| is_settlement(&p.kind))
        .or(ranked.first())
        .cloned()
}

const TO_KEYS: &[&str] = &[
    "to",
    "destination",
    "dest",
    "query",
    "q",
    "place",
    "name",
    "where",
];
const FROM_KEYS: &[&str] = &["from", "start", "origin", "near"];
const PROFILE_KEYS: &[&str] = &["profile", "mode", "by", "travel", "travel_mode"];

fn is_me(s: &str) -> bool {
    matches!(
        s.trim().to_lowercase().as_str(),
        "me" | "here" | "my location" | "i'm here" | "i’m here" | "current location" | "my spot"
    )
}

/// Run `get_directions`. `here` is the user's "I'm here" spot.
pub fn directions(maps: &Maps, arguments: &str, here: Option<(f64, f64)>) -> ToolOutput {
    let args = parse(arguments);
    let Some(raw_to) = arg(&args, TO_KEYS) else {
        return ToolOutput {
            content:
                "Error: get_directions needs a destination, for example {\"to\": \"hospital\"}."
                    .into(),
            show: None,
        };
    };
    let profile = arg(&args, PROFILE_KEYS)
        .and_then(|p| Profile::parse(&p))
        .unwrap_or(Profile::Car);
    let by = match profile {
        Profile::Car => "by car",
        Profile::Foot => "on foot",
    };
    let (start_name, start) = match arg(&args, FROM_KEYS).filter(|f| !is_me(f)) {
        Some(f) => match resolve_near(maps, &f) {
            Some(p) => (p.name.clone(), (p.lat, p.lon)),
            None => {
                return ToolOutput {
                    content: format!(
                        "The start \"{f}\" is not on the offline map. Ask the user for a start that is on the map, or to tap \"I'm here\" on the map. Do not guess."
                    ),
                    show: None,
                };
            }
        },
        None => match here {
            Some(h) => ("the user's \"I'm here\" spot".to_string(), h),
            None => {
                return ToolOutput {
                    content: "No start point: the user has not set \"I'm here\" on the map and named no start. Ask where they are starting from (a town or place on the map), or ask them to open the map and tap \"I'm here\". The app has no GPS. Do not guess a start.".into(),
                    show: None,
                };
            }
        },
    };
    let q = strip_filler(&raw_to);
    let found = maps.find(
        &q,
        Some(start),
        |p| p.name.eq_ignore_ascii_case(&start_name) && is_settlement(&p.kind),
        ROUTE_CANDIDATES,
    );
    let near: Vec<(Place, f64)> = match found {
        Ok(v) => v.into_iter().map(|(p, d)| (p, d.unwrap_or(0.0))).collect(),
        Err(e) => {
            return ToolOutput {
                content: format!("Error: map search failed: {e}"),
                show: None,
            };
        }
    };
    if near.is_empty() {
        return ToolOutput {
            content: format!(
                "No places named or of kind \"{q}\" on the offline map. Tell the user the map has nothing for this; do not guess a location."
            ),
            show: None,
        };
    }
    let mut best: Option<(Place, crate::roads::Route)> = None;
    let mut failure = None;
    for (p, _) in &near {
        match maps.route(start, (p.lat, p.lon), profile) {
            Ok((_, r)) => {
                if best.as_ref().is_none_or(|(_, b)| r.time_s < b.time_s) {
                    best = Some((p.clone(), r));
                }
            }
            Err(e) => failure = Some(e.to_string()),
        }
    }
    let Some((dest, route)) = best else {
        let (p, d) = &near[0];
        return ToolOutput {
            content: format!(
                "No route by road from {start_name} to {}: {} It is {:.1} km ({:.1} mi) away in a straight line. Tell the user the offline road map has no route, and give the straight-line distance only.",
                place_line(p),
                failure.unwrap_or_default(),
                d,
                d * 0.621371
            ),
            show: Some(show(p)),
        };
    };
    let mut content = format!(
        "Route {by} from {start_name} to {} at {:.4}, {:.4}: {}, {}.\n",
        place_line(&dest),
        dest.lat,
        dest.lon,
        format_distance(route.distance_m),
        format_duration(route.time_s)
    );
    if near.len() > 1 {
        content.push_str(&format!(
            "It is the quickest of the {} nearest matches by road.\n",
            near.len()
        ));
    }
    if route.start.dist_m >= 30.0 {
        content.push_str(&format!(
            "The start is {} from the nearest road.\n",
            format_distance(route.start.dist_m)
        ));
    }
    content.push_str("Steps:\n");
    for (i, s) in route.steps.iter().take(MAX_STEPS).enumerate() {
        if s.maneuver == "arrive" {
            content.push_str(&format!("{}. {}\n", i + 1, s.instruction));
        } else {
            content.push_str(&format!(
                "{}. {} ({})\n",
                i + 1,
                s.instruction,
                format_distance(s.distance_m)
            ));
        }
    }
    if route.steps.len() > MAX_STEPS {
        content.push_str(&format!(
            "...and {} more steps, shown on the map.\n",
            route.steps.len() - MAX_STEPS
        ));
    }
    content.push_str(&format!(
        "The app is showing this route on the map. Tell the user: {}",
        crate::roads::NOTICE
    ));
    let mut s = show(&dest);
    s.route = Some(RouteLink {
        from: [start.0, start.1],
        from_name: if start_name.starts_with("the user's") {
            "I’m here".into()
        } else {
            start_name.clone()
        },
        to: [dest.lat, dest.lon],
        profile,
        distance_m: route.distance_m.round(),
        time_s: route.time_s.round(),
    });
    ToolOutput {
        content,
        show: Some(s),
    }
}

/// Short UI label for a map tool call.
pub fn tool_label(name: &str, arguments: &str) -> String {
    if !is_directions_tool(name) {
        return label(arguments);
    }
    let args = parse(arguments);
    match (arg(&args, TO_KEYS), arg(&args, FROM_KEYS)) {
        (Some(t), Some(f)) if !is_me(&f) => {
            format!("Finding a route from {} to “{}”", trunc(&f), trunc(&t))
        }
        (Some(t), _) => format!("Finding a route to “{}”", trunc(&t)),
        _ => "Finding a route".into(),
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_the_user_never_named_is_dropped() {
        let q = "How do I get to the nearest hospital? I'm driving.";
        let a = drop_unasked_start(
            "get_directions",
            r#"{"to":"hospital","from":"Buncombe County, NC"}"#,
            q,
        );
        assert_eq!(parse(&a), json!({ "to": "hospital" }));
        let a = drop_unasked_start(
            "find_place",
            r#"{"query":"hospital","near":"Buncombe County, NC"}"#,
            q,
        );
        assert_eq!(parse(&a), json!({ "query": "hospital" }));
        // Named in the question: kept, whatever the case or a state after a comma.
        let named = r#"{"to":"hospital","from":"Weaverville, NC"}"#;
        assert_eq!(
            drop_unasked_start(
                "get_directions",
                named,
                "Route from weaverville to a hospital?"
            ),
            named
        );
        // "me" means the spot.
        let a = drop_unasked_start("get_directions", r#"{"to":"shelter","from":"me"}"#, q);
        assert_eq!(parse(&a), json!({ "to": "shelter" }));
        // Nothing to drop, or not JSON: unchanged.
        let plain = r#"{"query":"x"}"#;
        assert_eq!(drop_unasked_start("find_place", plain, q), plain);
        assert_eq!(drop_unasked_start("find_place", "hospital", q), "hospital");
    }
}
