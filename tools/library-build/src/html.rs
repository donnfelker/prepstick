//! HTML to plain markdown: headings, paragraphs, lists, and simple tables. Links keep
//! their text, images and page chrome (scripts, navigation, forms, figures) are dropped.

use scraper::{ElementRef, Html, Node, Selector};

/// Options for one conversion.
#[derive(Debug, Clone, Default)]
pub struct Options<'a> {
    /// CSS selectors tried in order; the first that matches is the content root.
    /// Empty (or none matching) means the whole `<body>`.
    pub roots: &'a [&'a str],
    /// Extra CSS selectors whose elements are removed.
    pub drop: &'a [&'a str],
    /// Stop at the first h2 whose text is one of these (for example "References").
    pub stop_headings: &'a [&'a str],
}

/// Tags whose whole subtree is skipped.
const SKIP_TAGS: &[&str] = &[
    "script", "style", "noscript", "nav", "footer", "header", "form", "button", "svg", "img",
    "figure", "iframe", "video", "audio", "select", "input", "label", "template", "aside", "math",
    "picture", "source", "head", "title", "meta", "link",
];

const BLOCK_TAGS: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "main",
    "blockquote",
    "dl",
    "dd",
    "dt",
    "pre",
    "address",
    "details",
    "summary",
    "center",
    "body",
    "html",
    "caption",
    "figcaption",
];

pub fn to_markdown(html: &str, opts: &Options<'_>) -> String {
    let doc = Html::parse_document(html);
    let drop: Vec<Selector> = opts
        .drop
        .iter()
        .filter_map(|s| Selector::parse(s).ok())
        .collect();
    let mut dropped = std::collections::HashSet::new();
    for sel in &drop {
        for el in doc.select(sel) {
            dropped.insert(el.id());
        }
    }
    let root = opts
        .roots
        .iter()
        .filter_map(|s| Selector::parse(s).ok())
        .find_map(|sel| doc.select(&sel).next())
        .or_else(|| {
            Selector::parse("body")
                .ok()
                .and_then(|s| doc.select(&s).next())
        })
        .unwrap_or_else(|| doc.root_element());
    let mut w = Writer {
        out: String::new(),
        line: String::new(),
        dropped: &dropped,
        stop: opts.stop_headings,
        stopped: false,
        list_depth: 0,
    };
    w.block(root);
    w.flush_line();
    tidy(&w.out)
}

struct Writer<'a> {
    out: String,
    line: String,
    dropped: &'a std::collections::HashSet<ego_tree::NodeId>,
    stop: &'a [&'a str],
    stopped: bool,
    list_depth: usize,
}

impl Writer<'_> {
    fn flush_line(&mut self) {
        let t = collapse(&self.line);
        if !t.is_empty() {
            self.out.push_str(&t);
            self.out.push('\n');
        }
        self.line.clear();
    }

    fn para_break(&mut self) {
        self.flush_line();
        if !self.out.ends_with("\n\n") && !self.out.is_empty() {
            self.out.push('\n');
        }
    }

    fn block(&mut self, el: ElementRef<'_>) {
        for child in el.children() {
            if self.stopped {
                return;
            }
            match child.value() {
                Node::Text(t) => self.line.push_str(t),
                Node::Element(_) => {
                    if let Some(c) = ElementRef::wrap(child) {
                        self.element(c);
                    }
                }
                _ => {}
            }
        }
    }

    fn element(&mut self, el: ElementRef<'_>) {
        if self.dropped.contains(&el.id()) {
            return;
        }
        let name = el.value().name();
        if SKIP_TAGS.contains(&name) || el.value().attr("hidden").is_some() {
            return;
        }
        if el.value().attr("aria-hidden").is_some_and(|v| v == "true") {
            return;
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name[1..].parse::<usize>().unwrap_or(2);
                let text = collapse(&el.text().collect::<String>());
                if level <= 2 && self.stop.iter().any(|s| text.eq_ignore_ascii_case(s)) {
                    self.stopped = true;
                    return;
                }
                self.para_break();
                if !text.is_empty() {
                    self.out.push_str(&"#".repeat(level));
                    self.out.push(' ');
                    self.out.push_str(&text);
                    self.out.push_str("\n\n");
                }
            }
            "br" => self.flush_line(),
            "hr" => self.para_break(),
            "ul" | "ol" => {
                self.para_break();
                self.list_depth += 1;
                let ordered = name == "ol";
                let mut n = 0;
                for child in el.children() {
                    let Some(c) = ElementRef::wrap(child) else {
                        continue;
                    };
                    if c.value().name() == "li" {
                        n += 1;
                        self.flush_line();
                        let marker = if ordered {
                            format!("{n}. ")
                        } else {
                            "- ".into()
                        };
                        let start = self.out.len();
                        self.block(c);
                        self.flush_line();
                        // Prefix the first line of the item with the marker.
                        let item = self.out.split_off(start);
                        let item = item.trim();
                        if !item.is_empty() {
                            let mut lines = item.lines();
                            if let Some(first) = lines.next() {
                                self.out.push_str(&marker);
                                self.out.push_str(first.trim_start_matches("- "));
                                self.out.push('\n');
                            }
                            for l in lines.filter(|l| !l.trim().is_empty()) {
                                self.out.push_str("  ");
                                self.out.push_str(l);
                                self.out.push('\n');
                            }
                        }
                    } else {
                        self.element(c);
                    }
                }
                self.list_depth -= 1;
                if self.list_depth == 0 {
                    self.para_break();
                }
            }
            "table" => {
                self.para_break();
                self.table(el);
                self.para_break();
            }
            "li" => {
                self.flush_line();
                self.line.push_str("- ");
                self.block(el);
                self.flush_line();
            }
            "td" | "th" => {
                self.block(el);
                self.line.push(' ');
            }
            _ if BLOCK_TAGS.contains(&name) => {
                self.para_break();
                self.block(el);
                self.para_break();
            }
            _ => {
                // Inline (a, span, strong, em, sup, ...): keep the text.
                self.block(el);
            }
        }
    }

    /// Text of an element without dropped or skipped descendants.
    fn visible_text(&self, el: ElementRef<'_>) -> String {
        let mut out = String::new();
        for child in el.children() {
            match child.value() {
                Node::Text(t) => out.push_str(t),
                Node::Element(e) => {
                    if self.dropped.contains(&child.id()) || SKIP_TAGS.contains(&e.name()) {
                        continue;
                    }
                    if let Some(c) = ElementRef::wrap(child) {
                        if e.name() == "br" || e.name() == "li" {
                            out.push(' ');
                        }
                        out.push_str(&self.visible_text(c));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// Tables become one line per row with cells joined by " | ".
    fn table(&mut self, el: ElementRef<'_>) {
        let Ok(tr) = Selector::parse("tr") else {
            return;
        };
        let Ok(cell) = Selector::parse("th, td") else {
            return;
        };
        for row in el.select(&tr) {
            let cells: Vec<String> = row
                .select(&cell)
                .filter(|c| !self.dropped.contains(&c.id()))
                .map(|c| collapse(&self.visible_text(c)))
                .filter(|c| !c.is_empty())
                .collect();
            if !cells.is_empty() {
                self.out.push_str(&cells.join(" | "));
                self.out.push('\n');
            }
        }
    }
}

/// Collapse runs of whitespace to one space and trim.
pub fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Trim lines, drop runs of blank lines, and end with one newline.
fn tidy(s: &str) -> String {
    let mut out = String::new();
    let mut blank = true;
    for line in s.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() {
            if !blank {
                out.push('\n');
            }
            blank = true;
        } else {
            out.push_str(l);
            out.push('\n');
            blank = false;
        }
    }
    let t = out.trim();
    if t.is_empty() {
        String::new()
    } else {
        format!("{t}\n")
    }
}

/// Text of the first element matching `selector`, collapsed.
pub fn select_text(html: &str, selector: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse(selector).ok()?;
    doc.select(&sel)
        .next()
        .map(|e| collapse(&e.text().collect::<String>()))
        .filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_common_blocks() {
        let html = r#"<html><body><nav>Menu</nav><main>
            <h1>Water</h1><p>Store <b>one gallon</b> per <a href="/x">person</a>.</p>
            <ul><li>Bleach</li><li>Boil <em>water</em><ul><li>1 minute</li></ul></li></ul>
            <ol><li>First</li><li>Second</li></ol>
            <table><tr><th>Volume</th><th>Bleach</th></tr><tr><td>1 quart</td><td>2 drops</td></tr></table>
            <img src="x.png"><script>var x</script>
            <h2>References</h2><p>Gone</p></main><footer>Foot</footer></body></html>"#;
        let md = to_markdown(
            html,
            &Options {
                roots: &["main"],
                drop: &[],
                stop_headings: &["References"],
            },
        );
        assert!(
            md.starts_with("# Water\n\nStore one gallon per person.\n"),
            "{md}"
        );
        assert!(
            md.contains("- Bleach\n- Boil water\n  - 1 minute\n"),
            "{md}"
        );
        assert!(md.contains("1. First\n2. Second\n"), "{md}");
        assert!(md.contains("Volume | Bleach\n1 quart | 2 drops\n"), "{md}");
        assert!(!md.contains("Menu") && !md.contains("Gone") && !md.contains("var x"));
    }

    #[test]
    fn drops_selected_elements() {
        let md = to_markdown(
            "<div id=c><p>Keep</p><div class=ad>Ad</div></div>",
            &Options {
                roots: &["#c"],
                drop: &[".ad"],
                stop_headings: &[],
            },
        );
        assert_eq!(md, "Keep\n");
    }
}
