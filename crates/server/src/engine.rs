//! Client for llama-server's OpenAI-compatible `/v1/chat/completions` stream.
//! Talks only to a loopback base URL.

use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use futures::StreamExt;
use futures::stream::BoxStream;
use reqwest::Url;
use serde_json::Value;

/// Build the reqwest client used for the engine. Proxies are off so loopback
/// traffic never leaves the machine through an HTTP_PROXY setting.
///
/// The launcher starts llama-server with `LLAMA_API_KEY` set to the session token,
/// so every request carries it as a Bearer token.
pub fn http_client(api_key: &str) -> anyhow::Result<reqwest::Client> {
    let mut auth = reqwest::header::HeaderValue::from_str(&format!("Bearer {api_key}"))
        .context("session token is not a valid header value")?;
    auth.set_sensitive(true);
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(reqwest::header::AUTHORIZATION, auth);
    Ok(reqwest::Client::builder()
        .no_proxy()
        .default_headers(headers)
        .connect_timeout(Duration::from_secs(5))
        .build()?)
}

/// `{base_url}/v1/chat/completions`, refusing anything that is not plain http on loopback.
pub fn completions_url(base_url: &str) -> anyhow::Result<Url> {
    let base = Url::parse(base_url).with_context(|| format!("bad engine URL {base_url}"))?;
    if base.scheme() != "http" {
        bail!("engine URL must be http on loopback, got {base_url}");
    }
    let loopback = match base.host_str() {
        Some(h) if h.eq_ignore_ascii_case("localhost") => true,
        Some(h) => h
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback()),
        None => false,
    };
    if !loopback {
        bail!("refusing non-loopback engine URL {base_url}");
    }
    Ok(base.join("/v1/chat/completions")?)
}

/// One piece of a streamed completion.
#[derive(Debug, Clone, PartialEq)]
pub enum Chunk {
    Content(String),
    ToolCall {
        index: u64,
        id: Option<String>,
        name: Option<String>,
        arguments: Option<String>,
    },
    Finish(String),
}

/// A finished tool call, assembled from its streamed fragments.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Default)]
pub struct ToolCallAccumulator {
    calls: BTreeMap<u64, ToolCall>,
}

impl ToolCallAccumulator {
    pub fn add(
        &mut self,
        index: u64,
        id: Option<String>,
        name: Option<String>,
        args: Option<String>,
    ) {
        let call = self.calls.entry(index).or_default();
        if let Some(id) = id.filter(|s| !s.is_empty()) {
            call.id = id;
        }
        if let Some(name) = name.filter(|s| !s.is_empty()) {
            call.name.push_str(&name);
        }
        if let Some(a) = args {
            call.arguments.push_str(&a);
        }
    }
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }
    pub fn finish(self) -> Vec<ToolCall> {
        self.calls
            .into_iter()
            .map(|(i, mut c)| {
                if c.id.is_empty() {
                    c.id = format!("call_{i}");
                }
                c
            })
            .collect()
    }
}

/// Parse one `data:` JSON payload into chunks. `reasoning_content` is ignored.
pub fn parse_payload(payload: &str) -> anyhow::Result<Vec<Chunk>> {
    let v: Value = serde_json::from_str(payload).context("engine sent invalid JSON")?;
    if let Some(err) = v.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| err.to_string());
        bail!("{msg}");
    }
    let mut out = Vec::new();
    let Some(choice) = v.get("choices").and_then(|c| c.get(0)) else {
        return Ok(out);
    };
    if let Some(delta) = choice.get("delta") {
        if let Some(text) = delta.get("content").and_then(Value::as_str)
            && !text.is_empty()
        {
            out.push(Chunk::Content(text.to_string()));
        }
        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for (pos, call) in calls.iter().enumerate() {
                let f = call.get("function");
                out.push(Chunk::ToolCall {
                    index: call
                        .get("index")
                        .and_then(Value::as_u64)
                        .unwrap_or(pos as u64),
                    id: call.get("id").and_then(Value::as_str).map(str::to_string),
                    name: f
                        .and_then(|f| f.get("name"))
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    arguments: f
                        .and_then(|f| f.get("arguments"))
                        .and_then(Value::as_str)
                        .map(str::to_string),
                });
            }
        }
    }
    if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
        out.push(Chunk::Finish(reason.to_string()));
    }
    Ok(out)
}

/// Splits an SSE byte stream into `data:` payloads.
#[derive(Default)]
pub struct SseLines {
    buf: Vec<u8>,
}

pub enum SseItem {
    Data(String),
    Done,
}

impl SseLines {
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<SseItem> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim_start();
                if data == "[DONE]" {
                    out.push(SseItem::Done);
                } else if !data.is_empty() {
                    out.push(SseItem::Data(data.to_string()));
                }
            }
        }
        out
    }
}

/// An open completion stream.
pub struct EngineStream {
    body: BoxStream<'static, reqwest::Result<Vec<u8>>>,
    lines: SseLines,
    pending: std::collections::VecDeque<Chunk>,
    done: bool,
}

impl EngineStream {
    pub async fn open(
        client: &reqwest::Client,
        base_url: &str,
        body: &Value,
    ) -> anyhow::Result<Self> {
        let url = completions_url(base_url)?;
        let resp = client
            .post(url)
            .json(body)
            .send()
            .await
            .map_err(|e| anyhow!("could not reach the model: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| {
                    v.pointer("/error/message")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or(text);
            bail!("the model returned {status}: {msg}");
        }
        Ok(Self {
            body: resp.bytes_stream().map(|r| r.map(|b| b.to_vec())).boxed(),
            lines: SseLines::default(),
            pending: Default::default(),
            done: false,
        })
    }

    /// Next chunk, or `None` at the end of the stream.
    pub async fn next(&mut self) -> anyhow::Result<Option<Chunk>> {
        loop {
            if let Some(c) = self.pending.pop_front() {
                return Ok(Some(c));
            }
            if self.done {
                return Ok(None);
            }
            match self.body.next().await {
                None => {
                    self.done = true;
                }
                Some(Err(e)) => bail!("lost the connection to the model: {e}"),
                Some(Ok(bytes)) => {
                    for item in self.lines.feed(&bytes) {
                        match item {
                            SseItem::Done => self.done = true,
                            SseItem::Data(d) => self.pending.extend(parse_payload(&d)?),
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_only() {
        assert!(completions_url("http://127.0.0.1:8080").is_ok());
        assert!(completions_url("http://localhost:8080/").is_ok());
        assert!(completions_url("http://[::1]:8080").is_ok());
        assert!(completions_url("http://10.0.0.1:8080").is_err());
        assert!(completions_url("https://127.0.0.1:8080").is_err());
        assert!(completions_url("http://example.com").is_err());
    }

    #[test]
    fn parses_tool_call_fragments_and_ignores_reasoning() {
        let mut lines = SseLines::default();
        let raw = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"hmm\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"type\":\"function\",\"function\":{\"name\":\"search_library\",\"arguments\":\"{\\\"qu\"}}]}}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"ery\\\":\\\"x\\\"}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let (a, b) = raw.as_bytes().split_at(57);
        let mut items = lines.feed(a);
        items.extend(lines.feed(b));
        let mut acc = ToolCallAccumulator::default();
        let mut finish = None;
        let mut done = false;
        for item in items {
            match item {
                SseItem::Done => done = true,
                SseItem::Data(d) => {
                    for c in parse_payload(&d).unwrap() {
                        match c {
                            Chunk::Content(t) => panic!("unexpected content {t}"),
                            Chunk::ToolCall {
                                index,
                                id,
                                name,
                                arguments,
                            } => acc.add(index, id, name, arguments),
                            Chunk::Finish(r) => finish = Some(r),
                        }
                    }
                }
            }
        }
        assert!(done);
        assert_eq!(finish.as_deref(), Some("tool_calls"));
        let calls = acc.finish();
        assert_eq!(
            calls,
            vec![ToolCall {
                id: "c1".into(),
                name: "search_library".into(),
                arguments: "{\"query\":\"x\"}".into()
            }]
        );
    }
}
