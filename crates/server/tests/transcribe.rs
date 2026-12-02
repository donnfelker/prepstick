//! Voice input end to end: `POST /api/transcribe` with a fake speech engine. Checks what
//! the engine is handed (16 kHz mono WAV), the limits, the lock, phones, and that nothing
//! is kept on disk.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use prepstick_common::speech::{BoxFuture, SpeechError, SpeechService, SpeechState};
use prepstick_common::{EngineState, HostInfo, Manifest, StickPaths, Tier};
use prepstick_server::{AppConfig, RunningServer, ServerOptions};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

const TOKEN: &str = "transcribe-test-token";

struct FakeSpeech {
    received: Mutex<Vec<Vec<u8>>>,
    reply: Mutex<Result<String, SpeechError>>,
}

impl FakeSpeech {
    fn replying(text: &str) -> Arc<Self> {
        Arc::new(Self {
            received: Mutex::new(Vec::new()),
            reply: Mutex::new(Ok(text.to_string())),
        })
    }
}

impl SpeechService for FakeSpeech {
    fn state(&self) -> SpeechState {
        SpeechState::Stopped
    }
    fn transcribe(&self, wav: Vec<u8>) -> BoxFuture<'_, Result<String, SpeechError>> {
        self.received.lock().unwrap().push(wav);
        let r = self.reply.lock().unwrap().clone();
        Box::pin(async move { r })
    }
}

struct H {
    _server: RunningServer,
    base: String,
    client: reqwest::Client,
    dir: tempfile::TempDir,
    _engine: watch::Sender<EngineState>,
    _control: mpsc::Receiver<prepstick_common::ControlEvent>,
}

impl H {
    async fn new(speech: Option<Arc<FakeSpeech>>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (etx, erx) = watch::channel(EngineState::NoModel);
        let (ctx, crx) = mpsc::channel(8);
        let config = AppConfig {
            paths: StickPaths::new(dir.path().join("stick")),
            data_dir: dir.path().join("data"),
            profile_warning: None,
            stick: Default::default(),
            session_token: TOKEN.into(),
            host: HostInfo::default(),
            host_tier: Tier::Standard,
            manifest: Some(Manifest {
                version: 1,
                repair_url: String::new(),
                models: vec![],
                embedding: None,
                speech: None,
            }),
            engine: erx,
            embedding: None,
            control: ctx,
            speech: speech.map(|s| s as Arc<dyn SpeechService>),
            port: 0,
        };
        let options = ServerOptions {
            lock_kdf: prepstick_server::TEST_KDF,
            ..ServerOptions::default()
        };
        let server = prepstick_server::start_with(config, options).await.unwrap();
        let base = format!("http://{}", server.addr);
        Self {
            _server: server,
            base,
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            dir,
            _engine: etx,
            _control: crx,
        }
    }

    fn req(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .header("X-Prepstick-Token", TOKEN)
    }

    async fn upload(&self, field: &str, name: &str, ctype: &str, bytes: &[u8]) -> (u16, Value) {
        let boundary = "prepsticktestboundary";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{name}\"\r\nContent-Type: {ctype}\r\n\r\n"
        )
        .into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let r = self
            .req(reqwest::Method::POST, "/api/transcribe")
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .send()
            .await
            .unwrap();
        let status = r.status().as_u16();
        (status, r.json().await.unwrap_or(Value::Null))
    }

    async fn status(&self) -> Value {
        self.req(reqwest::Method::GET, "/api/status")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}

fn clip(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../evals/voice/audio")
            .join(name),
    )
    .unwrap()
}

/// (sample rate, channels, bits, data length) from a canonical 44-byte WAV header.
fn wav_header(w: &[u8]) -> (u32, u16, u16, u32) {
    assert_eq!(&w[0..4], b"RIFF");
    assert_eq!(&w[8..16], b"WAVEfmt ");
    (
        u32::from_le_bytes(w[24..28].try_into().unwrap()),
        u16::from_le_bytes(w[22..24].try_into().unwrap()),
        u16::from_le_bytes(w[34..36].try_into().unwrap()),
        u32::from_le_bytes(w[40..44].try_into().unwrap()),
    )
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(files_under(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

#[tokio::test]
async fn wav_and_phone_m4a_reach_the_engine_as_16k_mono_wav() {
    let speech = FakeSpeech::replying(" What are the symptoms of carbon monoxide poisoning?\n");
    let h = H::new(Some(Arc::clone(&speech))).await;
    let st = h.status().await;
    assert_eq!(
        st["speech"],
        json!({ "available": true, "engine": { "state": "stopped" } })
    );

    let before: Vec<PathBuf> = files_under(h.dir.path());
    let (code, body) = h
        .upload("audio", "v08.wav", "audio/wav", &clip("v08.wav"))
        .await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(
        body["text"],
        "What are the symptoms of carbon monoxide poisoning?"
    );
    assert!(body["seconds"].as_f64().unwrap() > 2.0);

    // A phone voice recorder file (AAC in MP4 at 22.05 kHz) is decoded and resampled.
    let (code, body) = h
        .upload("audio", "v08.m4a", "audio/mp4", &clip("v08.m4a"))
        .await;
    assert_eq!(code, 200, "{body}");
    let got = speech.received.lock().unwrap().clone();
    assert_eq!(got.len(), 2);
    for w in &got {
        let (rate, ch, bits, len) = wav_header(w);
        assert_eq!((rate, ch, bits), (16_000, 1, 16));
        let secs = len as f64 / 32_000.0;
        assert!((3.0..3.6).contains(&secs), "{secs}");
    }
    // Nothing about the audio was written to the data folder.
    let after = files_under(h.dir.path());
    let new: Vec<_> = after
        .iter()
        .filter(|p| !before.contains(p))
        .filter(|p| !p.to_string_lossy().contains("prepstick.sqlite"))
        .collect();
    assert!(new.is_empty(), "new files: {new:?}");
}

#[tokio::test]
async fn limits_and_refusals() {
    let speech = FakeSpeech::replying("unused");
    let h = H::new(Some(Arc::clone(&speech))).await;
    // Silence: no engine call.
    let silent = {
        let data = vec![0u8; 16_000 * 2 * 2];
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&16_000u32.to_le_bytes());
        w.extend_from_slice(&32_000u32.to_le_bytes());
        w.extend_from_slice(&2u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(data.len() as u32).to_le_bytes());
        w.extend_from_slice(&data);
        w
    };
    let (code, body) = h.upload("audio", "s.wav", "audio/wav", &silent).await;
    assert_eq!(
        (code, body["error"]["code"].as_str()),
        (422, Some("no_speech"))
    );
    // Not audio, WebM, wrong field, too large.
    let (code, body) = h
        .upload("audio", "x.txt", "text/plain", b"hello there, not audio")
        .await;
    assert_eq!(
        (code, body["error"]["code"].as_str()),
        (415, Some("unsupported_type"))
    );
    let (code, _) = h
        .upload(
            "audio",
            "x.webm",
            "audio/webm",
            &[0x1A, 0x45, 0xDF, 0xA3, 1, 2, 3, 4],
        )
        .await;
    assert_eq!(code, 415);
    let (code, _) = h
        .upload("file", "v01.wav", "audio/wav", &clip("v01.wav"))
        .await;
    assert_eq!(code, 400);
    let huge = vec![0u8; 26 * 1024 * 1024];
    let (code, _) = h.upload("audio", "big.wav", "audio/wav", &huge).await;
    assert_eq!(code, 413);
    assert!(speech.received.lock().unwrap().is_empty());

    // Engine text that is only a sound tag counts as no speech.
    *speech.reply.lock().unwrap() = Ok("[BLANK_AUDIO]".into());
    let (code, body) = h
        .upload("audio", "v01.wav", "audio/wav", &clip("v01.wav"))
        .await;
    assert_eq!(
        (code, body["error"]["code"].as_str()),
        (422, Some("no_speech"))
    );
    // Engine failures are 503 with the engine's message.
    *speech.reply.lock().unwrap() = Err(SpeechError::Unavailable("No engine.".into()));
    let (code, body) = h
        .upload("audio", "v01.wav", "audio/wav", &clip("v01.wav"))
        .await;
    assert_eq!(code, 503);
    assert_eq!(body["error"]["code"], "speech_unavailable");
    assert_eq!(body["error"]["message"], "No engine.");
    *speech.reply.lock().unwrap() = Err(SpeechError::Failed("Stopped.".into()));
    let (code, body) = h
        .upload("audio", "v01.wav", "audio/wav", &clip("v01.wav"))
        .await;
    assert_eq!(
        (code, body["error"]["code"].as_str()),
        (503, Some("speech_failed"))
    );
}

#[tokio::test]
async fn without_a_speech_engine_voice_is_off() {
    let h = H::new(None).await;
    assert_eq!(h.status().await["speech"], json!({ "available": false }));
    let (code, body) = h
        .upload("audio", "v01.wav", "audio/wav", &clip("v01.wav"))
        .await;
    assert_eq!(
        (code, body["error"]["code"].as_str()),
        (503, Some("speech_unavailable"))
    );
}

#[tokio::test]
async fn locked_stick_refuses_dictation() {
    let speech = FakeSpeech::replying("How do I purify water?");
    let h = H::new(Some(Arc::clone(&speech))).await;
    let r = h
        .req(reqwest::Method::POST, "/api/lock/setup")
        .json(&json!({ "passphrase": "correct horse battery" }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    let r = h
        .req(reqwest::Method::POST, "/api/lock/lock")
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    let (code, body) = h
        .upload("audio", "v01.wav", "audio/wav", &clip("v01.wav"))
        .await;
    assert_eq!(
        (code, body["error"]["code"].as_str()),
        (423, Some("locked"))
    );
    assert!(speech.received.lock().unwrap().is_empty());
    let r = h
        .req(reqwest::Method::POST, "/api/lock/unlock")
        .json(&json!({ "passphrase": "correct horse battery" }))
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    let (code, body) = h
        .upload("audio", "v01.wav", "audio/wav", &clip("v01.wav"))
        .await;
    assert_eq!(
        (code, body["text"].as_str()),
        (200, Some("How do I purify water?"))
    );
}
