//! Text embeddings for hybrid search.
//!
//! An [`Embedder`] turns texts into vectors. [`HttpEmbedder`] asks a llama-server
//! started with `--embedding` on 127.0.0.1 (the OpenAI-style `/v1/embeddings`
//! endpoint). It speaks plain HTTP/1.1 over a loopback `TcpStream` and cannot reach
//! any other host: the address is always `127.0.0.1`.
//!
//! Models expect a task prefix on queries and documents (see [`EmbedSpec`]). The
//! library adds them; an `Embedder` embeds the texts exactly as given.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

/// What the library needs to know about an embedding model. Stored in the vector
/// file's header, so vectors and queries always use the same model and prefixes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbedSpec {
    /// Stable id, e.g. "bge-small-en-v1.5-q8_0".
    pub model_id: String,
    /// Lowercase hex SHA-256 of the GGUF file.
    pub model_sha256: String,
    pub dims: usize,
    /// Prepended to search queries.
    #[serde(default)]
    pub query_prefix: String,
    /// Prepended to passages before they are embedded.
    #[serde(default)]
    pub document_prefix: String,
    /// The engine's context per input, in tokens. Longer inputs are cut.
    pub max_tokens: usize,
}

impl EmbedSpec {
    /// Text embedded for a library or document passage.
    pub fn document_text(&self, title: &str, text: &str) -> String {
        format!("{}{}\n{}", self.document_prefix, title.trim(), text.trim())
    }

    /// Text embedded for a search query.
    pub fn query_text(&self, query: &str) -> String {
        let q: String = query.trim().chars().take(MAX_QUERY_CHARS).collect();
        format!("{}{q}", self.query_prefix)
    }
}

/// Queries longer than this are cut before embedding (they are search terms, not
/// documents; the model's context is small).
pub const MAX_QUERY_CHARS: usize = 1000;

pub trait Embedder: Send + Sync {
    /// One vector per text, in order. Texts are embedded as given.
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>>;
}

/// Scale `v` to unit length in place. A zero vector stays zero.
pub fn normalize(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        for x in v.iter_mut() {
            *x /= n;
        }
    }
}

/// Error text llama-server sends for an input longer than it can take, parsed into
/// (input tokens, tokens allowed).
pub fn too_long(message: &str) -> Option<(usize, usize)> {
    // "input (692 tokens) is larger than the max context size (512 tokens)"
    // "input (530 tokens) is too large to process. increase the physical batch size
    //  (current batch size: 512)"
    let number = |s: &str| -> Option<usize> {
        s.trim_start()
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    };
    let rest = message.split("input (").nth(1)?;
    let n = number(rest)?;
    let max = rest
        .split("context size (")
        .nth(1)
        .or_else(|| rest.split("batch size:").nth(1))
        .and_then(number)?;
    Some((n, max))
}

/// Embed `texts`, cutting any text the engine says is too long and trying again.
/// A batch with a too-long input is split so the others still go through together.
pub fn embed_fitting(e: &dyn Embedder, texts: &[String]) -> Result<Vec<Vec<f32>>> {
    match e.embed(texts) {
        Ok(v) => Ok(v),
        Err(err) => {
            let Some((n, max)) = too_long(&format!("{err:#}")) else {
                return Err(err);
            };
            if texts.len() > 1 {
                let mid = texts.len() / 2;
                let mut out = embed_fitting(e, &texts[..mid])?;
                out.extend(embed_fitting(e, &texts[mid..])?);
                return Ok(out);
            }
            // One text: keep the share of characters that should fit, with a margin.
            let chars = texts[0].chars().count();
            let keep = (chars * max * 9 / 10 / n.max(1)).min(chars.saturating_sub(1));
            if keep == 0 {
                return Err(err);
            }
            let cut: String = texts[0].chars().take(keep).collect();
            embed_fitting(e, &[cut])
        }
    }
}

/// Client for a loopback llama-server's `/v1/embeddings`.
pub struct HttpEmbedder {
    addr: SocketAddr,
    api_key: Option<String>,
    timeout: Duration,
}

impl HttpEmbedder {
    /// `port` on 127.0.0.1. `api_key` is sent as `Authorization: Bearer`.
    pub fn new(port: u16, api_key: Option<String>, timeout: Duration) -> Self {
        Self {
            addr: SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
            api_key,
            timeout,
        }
    }

    /// From a base URL like `http://127.0.0.1:8080`. Any other host is refused.
    pub fn from_base_url(url: &str, api_key: Option<String>, timeout: Duration) -> Result<Self> {
        let rest = url
            .trim_end_matches('/')
            .strip_prefix("http://127.0.0.1:")
            .ok_or_else(|| {
                anyhow!("embedding engine must be http://127.0.0.1:<port>, got {url}")
            })?;
        let port: u16 = rest
            .parse()
            .with_context(|| format!("bad port in embedding engine URL {url}"))?;
        Ok(Self::new(port, api_key, timeout))
    }

    fn post(&self, path: &str, body: &[u8]) -> Result<(u16, Vec<u8>)> {
        let mut stream = TcpStream::connect_timeout(&self.addr, self.timeout)
            .with_context(|| format!("connecting to the embedding engine on {}", self.addr))?;
        stream.set_read_timeout(Some(self.timeout))?;
        stream.set_write_timeout(Some(self.timeout))?;
        let mut head = format!(
            "POST {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            self.addr,
            body.len()
        );
        if let Some(k) = &self.api_key {
            head.push_str(&format!("Authorization: Bearer {k}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes())?;
        stream.write_all(body)?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .context("reading the embedding engine's reply")?;
        parse_response(&raw)
    }
}

/// Status and body of an HTTP/1.1 response read to the end (`Connection: close`).
fn parse_response(raw: &[u8]) -> Result<(u16, Vec<u8>)> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| anyhow!("incomplete reply from the embedding engine"))?;
    let head = std::str::from_utf8(&raw[..split]).context("reply headers are not UTF-8")?;
    let body = &raw[split + 4..];
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| anyhow!("no status in the embedding engine's reply"))?;
    let chunked = head.lines().any(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("transfer-encoding:") && l.contains("chunked")
    });
    let body = if chunked {
        dechunk(body)?
    } else {
        body.to_vec()
    };
    Ok((status, body))
}

fn dechunk(mut b: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let eol = b
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| anyhow!("bad chunked reply"))?;
        let size_text = std::str::from_utf8(&b[..eol])?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .context("bad chunk size")?;
        b = &b[eol + 2..];
        if size == 0 {
            return Ok(out);
        }
        if b.len() < size {
            bail!("truncated chunked reply");
        }
        out.extend_from_slice(&b[..size]);
        b = b.get(size + 2..).unwrap_or(&[]);
    }
}

#[derive(Deserialize)]
struct EmbeddingsReply {
    data: Vec<EmbeddingItem>,
}

#[derive(Deserialize)]
struct EmbeddingItem {
    #[serde(default)]
    index: Option<usize>,
    embedding: Vec<f32>,
}

impl Embedder for HttpEmbedder {
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let body = serde_json::to_vec(&serde_json::json!({ "input": texts }))?;
        let (status, reply) = self.post("/v1/embeddings", &body)?;
        if status != 200 {
            let text = String::from_utf8_lossy(&reply);
            bail!(
                "embedding engine answered {status}: {}",
                text.chars().take(300).collect::<String>()
            );
        }
        let parsed: EmbeddingsReply =
            serde_json::from_slice(&reply).context("parsing the embedding engine's reply")?;
        if parsed.data.len() != texts.len() {
            bail!(
                "embedding engine returned {} vectors for {} texts",
                parsed.data.len(),
                texts.len()
            );
        }
        let mut out: Vec<Option<Vec<f32>>> = vec![None; texts.len()];
        for (i, item) in parsed.data.into_iter().enumerate() {
            let at = item.index.unwrap_or(i);
            let slot = out
                .get_mut(at)
                .ok_or_else(|| anyhow!("embedding index {at} out of range"))?;
            let mut v = item.embedding;
            normalize(&mut v);
            *slot = Some(v);
        }
        out.into_iter()
            .map(|v| v.ok_or_else(|| anyhow!("embedding engine skipped an input")))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_too_long_message() {
        let m = "embedding engine answered 400: {\"error\":{\"message\":\"input (692 tokens) is larger than the max context size (512 tokens). skipping\"}}";
        assert_eq!(too_long(m), Some((692, 512)));
        let b = "embedding engine answered 500: {\"error\":{\"code\":500,\"message\":\"input (530 tokens) is too large to process. increase the physical batch size (current batch size: 512)\"}}";
        assert_eq!(too_long(b), Some((530, 512)));
        assert_eq!(too_long("something else"), None);
    }

    #[test]
    fn parses_plain_and_chunked_replies() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(parse_response(plain).unwrap(), (200, b"{}".to_vec()));
        let chunked =
            b"HTTP/1.1 400 Bad Request\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n";
        assert_eq!(parse_response(chunked).unwrap(), (400, b"abcde".to_vec()));
        assert!(parse_response(b"HTTP/1.1 200").is_err());
    }

    #[test]
    fn only_loopback_urls() {
        let t = Duration::from_secs(1);
        assert!(HttpEmbedder::from_base_url("http://127.0.0.1:8080/", None, t).is_ok());
        assert!(HttpEmbedder::from_base_url("http://example.com:80", None, t).is_err());
        assert!(HttpEmbedder::from_base_url("https://127.0.0.1:8080", None, t).is_err());
    }

    struct Short;
    impl Embedder for Short {
        fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
            for t in texts {
                let n = t.chars().count();
                if n > 10 {
                    bail!("input ({n} tokens) is larger than the max context size (10 tokens)");
                }
            }
            Ok(texts.iter().map(|t| vec![t.len() as f32]).collect())
        }
    }

    #[test]
    fn long_inputs_are_cut_to_fit() {
        let texts = vec!["short".to_string(), "x".repeat(40), "ok".to_string()];
        let v = embed_fitting(&Short, &texts).unwrap();
        assert_eq!(v.len(), 3);
        assert_eq!(v[0], vec![5.0]);
        assert!(v[1][0] <= 10.0);
        assert_eq!(v[2], vec![2.0]);
    }

    #[test]
    fn prefixes_and_normalize() {
        let s = EmbedSpec {
            model_id: "m".into(),
            model_sha256: String::new(),
            dims: 2,
            query_prefix: "q: ".into(),
            document_prefix: "d: ".into(),
            max_tokens: 512,
        };
        assert_eq!(s.query_text("  boil water "), "q: boil water");
        assert_eq!(s.document_text("Title", "Body"), "d: Title\nBody");
        let mut v = vec![3.0, 4.0];
        normalize(&mut v);
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
    }
}
