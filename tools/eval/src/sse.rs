//! Minimal parser for the app's `text/event-stream` replies.

/// One parsed event: `event:` name (default `message`) and joined `data:` lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub name: String,
    pub data: String,
}

/// Feeds bytes in, yields complete events. Handles `\n` and `\r\n` line ends
/// and events split across chunks.
#[derive(Debug, Default)]
pub struct SseParser {
    buf: String,
}

impl SseParser {
    pub fn push(&mut self, chunk: &str) -> Vec<SseEvent> {
        self.buf.push_str(&chunk.replace("\r\n", "\n"));
        let mut out = Vec::new();
        while let Some(end) = self.buf.find("\n\n") {
            let block: String = self.buf.drain(..end + 2).collect();
            if let Some(ev) = parse_block(&block) {
                out.push(ev);
            }
        }
        out
    }
}

fn parse_block(block: &str) -> Option<SseEvent> {
    let mut name = None;
    let mut data: Vec<&str> = Vec::new();
    for line in block.lines() {
        if let Some(v) = line.strip_prefix("event:") {
            name = Some(v.trim_start().to_string());
        } else if let Some(v) = line.strip_prefix("data:") {
            data.push(v.strip_prefix(' ').unwrap_or(v));
        }
    }
    if name.is_none() && data.is_empty() {
        return None;
    }
    Some(SseEvent {
        name: name.unwrap_or_else(|| "message".into()),
        data: data.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_split_events() {
        let mut p = SseParser::default();
        assert!(p.push("event: delta\ndata: {\"te").is_empty());
        let evs = p.push("xt\":\"hi\"}\n\nevent: done\r\ndata: {}\r\n\r\n: ping\n\n");
        assert_eq!(evs.len(), 2);
        assert_eq!(evs[0].name, "delta");
        assert_eq!(evs[0].data, "{\"text\":\"hi\"}");
        assert_eq!(evs[1].name, "done");
    }
}
