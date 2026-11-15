//! Voice input: `POST /api/transcribe`. The upload (a recording from the browser, or a
//! phone's voice recorder file) is decoded in memory, mixed to mono, resampled to 16 kHz,
//! checked for length and for speech, written as a 16-bit WAV, and handed to the speech
//! engine. The text comes back for the composer. Nothing is written to disk and nothing
//! is logged but sizes. See `docs/decisions/2026-11-14-transcribe-api.md`.

use std::io::Cursor;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use prepstick_common::speech::{SPEECH_SAMPLE_RATE, SpeechError};
use serde_json::{Value, json};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// One upload, at most. A 2-minute 48 kHz stereo 16-bit WAV is 23 MB.
pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
/// Request body limit for the route (the form adds a little).
pub const BODY_LIMIT: usize = MAX_AUDIO_BYTES + 64 * 1024;
/// Longest recording, in seconds.
pub const MAX_SECONDS: f64 = 120.0;
/// Shortest recording, in seconds.
pub const MIN_SECONDS: f64 = 0.3;
/// A recording whose loudest 30 ms stretch is quieter than this (RMS, full scale 1.0,
/// about -46 dBFS) has no speech in it. Whisper tends to invent words for silence.
pub const SILENCE_RMS: f32 = 0.005;

pub const MSG_UNAVAILABLE: &str = "Voice input is not available on this computer.";
pub const MSG_NO_SPEECH: &str = "No speech was heard. Try again, closer to the microphone.";
pub const MSG_TOO_LONG: &str = "Recordings can be up to 2 minutes.";
pub const MSG_TOO_SHORT: &str = "That recording is too short. Hold the button and speak.";
pub const MSG_TOO_LARGE: &str = "Recordings can be up to 25 MB.";
pub const MSG_UNREADABLE: &str = "That recording could not be read. Try the microphone button, or a WAV, M4A, MP3, FLAC, or Ogg file.";
pub const MSG_WEBM: &str = "That recording is WebM or Opus audio, which Prep Stick cannot read. Try the microphone button, or a WAV, M4A, MP3, FLAC, or Ogg file.";

fn too_large() -> ApiError {
    ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", MSG_TOO_LARGE)
}

fn unsupported(msg: &str) -> ApiError {
    ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_type", msg)
}

fn no_speech() -> ApiError {
    ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "no_speech", MSG_NO_SPEECH)
}

/// Containers we can open, by their first bytes. Anything else is refused before any
/// decoder sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Wav,
    Mp4,
    Mp3,
    Flac,
    Ogg,
}

impl Container {
    fn extension(self) -> &'static str {
        match self {
            Container::Wav => "wav",
            Container::Mp4 => "m4a",
            Container::Mp3 => "mp3",
            Container::Flac => "flac",
            Container::Ogg => "ogg",
        }
    }
}

pub fn sniff(b: &[u8]) -> Result<Container, ApiError> {
    if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE" {
        return Ok(Container::Wav);
    }
    if b.len() >= 12 && &b[4..8] == b"ftyp" {
        return Ok(Container::Mp4);
    }
    if b.starts_with(b"fLaC") {
        return Ok(Container::Flac);
    }
    if b.starts_with(b"OggS") {
        return Ok(Container::Ogg);
    }
    if b.starts_with(b"ID3") || (b.len() >= 2 && b[0] == 0xFF && b[1] & 0xE0 == 0xE0) {
        return Ok(Container::Mp3);
    }
    if b.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Err(unsupported(MSG_WEBM));
    }
    Err(unsupported(MSG_UNREADABLE))
}

/// Highest sample rate read (studio recorders go to 192 kHz).
pub const MAX_SAMPLE_RATE: u32 = 192_000;
/// Mono samples decoded at most: [`MAX_SECONDS`] at [`MAX_SAMPLE_RATE`], about 92 MB
/// of f32, whatever the file claims.
pub const MAX_DECODED_SAMPLES: usize = ((MAX_SECONDS + 0.5) * MAX_SAMPLE_RATE as f64) as usize;

/// Recordings are decoded one at a time across all requests, so several uploads at
/// once cannot add up their decode memory. Taken around [`prepare`].
pub static DECODE_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// Decode to mono f32 at the file's own rate. Stops (and refuses) past [`MAX_SECONDS`]
/// or [`MAX_DECODED_SAMPLES`]; a rate over [`MAX_SAMPLE_RATE`] is refused.
pub fn decode_mono(bytes: Vec<u8>) -> Result<(Vec<f32>, u32), ApiError> {
    let container = sniff(&bytes)?;
    let unreadable = |e: SymError| {
        tracing::debug!("audio decode: {e}");
        ApiError::bad_request(MSG_UNREADABLE)
    };
    let mss = MediaSourceStream::new(
        Box::new(Cursor::new(bytes)),
        MediaSourceStreamOptions::default(),
    );
    let mut hint = Hint::new();
    hint.with_extension(container.extension());
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(unreadable)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| ApiError::bad_request(MSG_UNREADABLE))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| ApiError::bad_request(MSG_UNREADABLE))?
        .clone();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| {
            tracing::debug!("audio codec: {e}");
            unsupported(MSG_UNREADABLE)
        })?;
    let mut rate = params.sample_rate.unwrap_or(0);
    let mut mono: Vec<f32> = Vec::new();
    let mut interleaved: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            // A file cut short (a phone recording stopped early) keeps what was read.
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(unreadable(e)),
        };
        if packet.track_id != track_id {
            continue;
        }
        let buf = match decoder.decode(&packet) {
            Ok(b) => b,
            // A damaged packet is skipped, like players do.
            Err(SymError::DecodeError(_)) => continue,
            Err(e) => return Err(unreadable(e)),
        };
        let spec = buf.spec();
        rate = spec.rate();
        let channels = spec.channels().count().max(1);
        interleaved.clear();
        buf.copy_to_vec_interleaved(&mut interleaved);
        for frame in interleaved.chunks_exact(channels) {
            mono.push(frame.iter().sum::<f32>() / channels as f32);
        }
        if rate > MAX_SAMPLE_RATE {
            return Err(unsupported(MSG_UNREADABLE));
        }
        // Also by count: a file can change its rate mid-stream.
        if mono.len() > MAX_DECODED_SAMPLES
            || (rate > 0 && mono.len() as f64 / rate as f64 > MAX_SECONDS + 0.5)
        {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "too_long",
                MSG_TOO_LONG,
            ));
        }
    }
    if rate == 0 || mono.is_empty() {
        return Err(ApiError::bad_request(MSG_UNREADABLE));
    }
    Ok((mono, rate))
}

/// Resample mono audio to `to` Hz with a windowed-sinc filter (Blackman window). When
/// going down in rate the cutoff moves down with it, so nothing above the new Nyquist
/// frequency folds back into the speech band.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    // Zero crossings of the kernel on each side, and table steps per input sample.
    const ZERO_CROSSINGS: f64 = 16.0;
    const STEPS: f64 = 256.0;
    let ratio = to as f64 / from as f64;
    // Cutoff as a fraction of the input Nyquist frequency, a little under the output's.
    let cutoff = ratio.min(1.0) * 0.95;
    let half = (ZERO_CROSSINGS / cutoff).ceil();
    // The kernel, tabulated over [0, half] input samples (it is symmetric).
    let table: Vec<f32> = (0..=(half * STEPS) as usize + 1)
        .map(|j| {
            let x = j as f64 / STEPS;
            if x >= half {
                return 0.0;
            }
            let sinc = if x < 1e-9 {
                1.0
            } else {
                let a = std::f64::consts::PI * x * cutoff;
                a.sin() / a
            };
            // Blackman window over [-half, half].
            let p = std::f64::consts::PI * (x / half + 1.0);
            (sinc * (0.42 - 0.5 * p.cos() + 0.08 * (2.0 * p).cos())) as f32
        })
        .collect();
    let kernel = |x: f64| -> f32 {
        let pos = x.abs() * STEPS;
        let j = pos as usize;
        if j + 1 >= table.len() {
            return 0.0;
        }
        let frac = (pos - j as f64) as f32;
        table[j] + (table[j + 1] - table[j]) * frac
    };
    let reach = half as i64;
    let n = input.len() as i64;
    let out_len = (input.len() as f64 * ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let t = i as f64 / ratio;
        let center = t.floor() as i64;
        let (mut acc, mut norm) = (0.0f32, 0.0f32);
        for k in (center - reach + 1).max(0)..=(center + reach).min(n - 1) {
            let h = kernel(t - k as f64);
            acc += input[k as usize] * h;
            norm += h;
        }
        out.push(if norm.abs() > 1e-6 { acc / norm } else { 0.0 });
    }
    out
}

/// The loudest 30 ms stretch, as RMS.
pub fn peak_rms(samples: &[f32], rate: u32) -> f32 {
    let frame = (rate as usize * 30 / 1000).max(1);
    samples
        .chunks(frame)
        .map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt())
        .fold(0.0, f32::max)
}

/// 16-bit PCM mono WAV.
pub fn wav_bytes(samples: &[f32], rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Upload bytes to the WAV the engine gets, plus the length in seconds. Blocking.
pub fn prepare(bytes: Vec<u8>) -> Result<(Vec<u8>, f64), ApiError> {
    let (mono, rate) = decode_mono(bytes)?;
    let seconds = mono.len() as f64 / rate as f64;
    if seconds > MAX_SECONDS + 0.5 {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_long",
            MSG_TOO_LONG,
        ));
    }
    if seconds < MIN_SECONDS {
        return Err(ApiError::bad_request(MSG_TOO_SHORT));
    }
    if peak_rms(&mono, rate) < SILENCE_RMS {
        return Err(no_speech());
    }
    let pcm = resample(&mono, rate, SPEECH_SAMPLE_RATE);
    Ok((wav_bytes(&pcm, SPEECH_SAMPLE_RATE), seconds))
}

/// Tidy the engine's text: drop bracketed sound tags (`[BLANK_AUDIO]`, `[Music]`), a text
/// that is only a parenthesized sound note (`(wind blowing)`), and extra spaces.
pub fn clean_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0u32;
    for c in raw.chars() {
        match c {
            '[' => depth += 1,
            ']' if depth > 0 => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let text = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = text.trim();
    if t.starts_with('(') && t.ends_with(')') && !t[1..t.len() - 1].contains(['(', ')']) {
        return String::new();
    }
    t.to_string()
}

/// Read the `audio` field of the form, up to [`MAX_AUDIO_BYTES`].
async fn read_audio(multipart: &mut Multipart) -> ApiResult<Vec<u8>> {
    let mut field = loop {
        match multipart.next_field().await {
            Ok(Some(f)) if f.name() == Some("audio") => break f,
            Ok(Some(_)) => continue,
            Ok(None) => {
                return Err(ApiError::bad_request(
                    "Add the recording in the \"audio\" field.",
                ));
            }
            Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => return Err(too_large()),
            Err(e) => {
                return Err(ApiError::bad_request(format!(
                    "Could not read the upload: {e}"
                )));
            }
        }
    };
    let mut bytes = Vec::new();
    loop {
        match field.chunk().await {
            Ok(Some(chunk)) => {
                if bytes.len() + chunk.len() > MAX_AUDIO_BYTES {
                    return Err(too_large());
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => return Err(too_large()),
            Err(e) => {
                return Err(ApiError::bad_request(format!(
                    "Could not read the upload: {e}"
                )));
            }
        }
    }
    if bytes.is_empty() {
        return Err(ApiError::bad_request("The recording is empty."));
    }
    Ok(bytes)
}

/// `POST /api/transcribe` (multipart, field `audio`) → `{ "text", "seconds" }`.
pub async fn transcribe(
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> ApiResult<Json<Value>> {
    let Some(speech) = state.speech.clone() else {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "speech_unavailable",
            MSG_UNAVAILABLE,
        ));
    };
    let bytes = read_audio(&mut multipart).await?;
    let upload_len = bytes.len();
    let (wav, seconds) = {
        let _slot = DECODE_SLOT.acquire().await.map_err(ApiError::internal)?;
        tokio::task::spawn_blocking(move || prepare(bytes))
            .await
            .map_err(ApiError::internal)??
    };
    let started = std::time::Instant::now();
    let raw = speech.transcribe(wav).await.map_err(|e| match e {
        SpeechError::Unavailable(m) => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "speech_unavailable", m)
        }
        SpeechError::Failed(m) => {
            ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "speech_failed", m)
        }
        SpeechError::ShuttingDown => ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "speech_unavailable",
            e.to_string(),
        ),
    })?;
    let text = clean_text(&raw);
    // Sizes and times only: the words stay out of the log.
    tracing::info!(
        upload_len,
        seconds = format!("{seconds:.1}"),
        ms = started.elapsed().as_millis() as u64,
        words = text.split_whitespace().count(),
        "transcribed"
    );
    if text.is_empty() {
        return Err(no_speech());
    }
    Ok(Json(
        json!({ "text": text, "seconds": (seconds * 10.0).round() / 10.0 }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, seconds: f64, freq: f64, amp: f32) -> Vec<f32> {
        (0..(rate as f64 * seconds) as usize)
            .map(|i| {
                (amp as f64 * (2.0 * std::f64::consts::PI * freq * i as f64 / rate as f64).sin())
                    as f32
            })
            .collect()
    }

    #[test]
    fn sniffs_known_containers_and_refuses_others() {
        assert_eq!(sniff(b"RIFF\0\0\0\0WAVEfmt ").unwrap(), Container::Wav);
        assert_eq!(sniff(b"\0\0\0\x20ftypM4A ").unwrap(), Container::Mp4);
        assert_eq!(sniff(b"fLaC\0\0\0\0").unwrap(), Container::Flac);
        assert_eq!(sniff(b"OggS\0\0").unwrap(), Container::Ogg);
        assert_eq!(sniff(b"ID3\x04\0").unwrap(), Container::Mp3);
        assert_eq!(sniff(&[0xFF, 0xFB, 0x90, 0x00]).unwrap(), Container::Mp3);
        let webm = sniff(&[0x1A, 0x45, 0xDF, 0xA3, 0, 0]).unwrap_err();
        assert_eq!(webm.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(webm.message, MSG_WEBM);
        assert_eq!(sniff(b"hello world!").unwrap_err().code, "unsupported_type");
    }

    #[test]
    fn wav_round_trips_through_the_decoder() {
        let samples = tone(16_000, 1.0, 440.0, 0.5);
        let wav = wav_bytes(&samples, 16_000);
        assert_eq!(wav.len(), 44 + samples.len() * 2);
        let (mono, rate) = decode_mono(wav).unwrap();
        assert_eq!(rate, 16_000);
        assert_eq!(mono.len(), samples.len());
        assert!((mono[100] - samples[100]).abs() < 1e-3);
    }

    #[test]
    fn resample_keeps_speech_band_and_drops_what_cannot_fit() {
        // 1 kHz survives 48 kHz -> 16 kHz at about the same level.
        let low = resample(&tone(48_000, 0.5, 1000.0, 0.5), 48_000, 16_000);
        assert_eq!(low.len(), 8_000);
        let rms = peak_rms(&low[400..7600], 16_000);
        assert!((rms - 0.5 / 2f32.sqrt()).abs() < 0.02, "{rms}");
        // 12 kHz cannot exist at 16 kHz; it must not fold back as a 4 kHz tone.
        let high = resample(&tone(48_000, 0.5, 12_000.0, 0.5), 48_000, 16_000);
        assert!(peak_rms(&high[400..7600], 16_000) < 0.02);
        // Up from 8 kHz works too.
        let up = resample(&tone(8_000, 0.5, 500.0, 0.5), 8_000, 16_000);
        assert_eq!(up.len(), 8_000);
        assert!((peak_rms(&up[400..7600], 16_000) - 0.354).abs() < 0.02);
        assert_eq!(resample(&[0.1, 0.2], 16_000, 16_000), vec![0.1, 0.2]);
    }

    #[test]
    fn prepare_checks_length_and_silence() {
        let speechy = wav_bytes(&tone(44_100, 2.0, 300.0, 0.3), 44_100);
        let (wav, secs) = prepare(speechy).unwrap();
        assert!((secs - 2.0).abs() < 0.01);
        // 16 kHz mono 16-bit, two seconds.
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 1);
        assert_eq!(wav.len(), 44 + 32_000 * 2);

        let silent = wav_bytes(&vec![0.0005; 16_000 * 2], 16_000);
        assert_eq!(prepare(silent).unwrap_err().code, "no_speech");
        let short = wav_bytes(&tone(16_000, 0.1, 300.0, 0.3), 16_000);
        assert_eq!(prepare(short).unwrap_err().message, MSG_TOO_SHORT);
        let long = wav_bytes(&tone(8_000, 121.0, 300.0, 0.3), 8_000);
        let e = prepare(long).unwrap_err();
        assert_eq!(
            (e.status, e.code),
            (StatusCode::PAYLOAD_TOO_LARGE, "too_long")
        );
        assert_eq!(
            prepare(b"RIFF\0\0\0\0WAVEjunkjunk".to_vec())
                .unwrap_err()
                .code,
            "bad_request"
        );
    }

    #[test]
    fn a_rate_past_the_limit_is_refused() {
        // A header claiming 1 MHz: refused before it can fill memory.
        let wav = wav_bytes(&tone(16_000, 0.5, 300.0, 0.3), 1_000_000);
        let e = decode_mono(wav).unwrap_err();
        assert_eq!(e.code, "unsupported_type");
        // 192 kHz is still read.
        let ok = wav_bytes(&tone(192_000, 0.5, 300.0, 0.3), 192_000);
        assert_eq!(decode_mono(ok).unwrap().1, 192_000);
        assert_eq!(MAX_DECODED_SAMPLES, 23_136_000);
    }

    #[test]
    fn stereo_is_mixed_to_mono() {
        // Left a tone, right silent: mono is half the tone.
        let rate = 16_000u32;
        let left = tone(rate, 0.5, 300.0, 0.4);
        let mut data = Vec::new();
        for s in &left {
            data.extend_from_slice(&((s * 32767.0) as i16).to_le_bytes());
            data.extend_from_slice(&0i16.to_le_bytes());
        }
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let (mono, _) = decode_mono(wav).unwrap();
        assert_eq!(mono.len(), left.len());
        assert!((peak_rms(&mono, rate) - 0.2 / 2f32.sqrt()).abs() < 0.01);
    }

    #[test]
    fn text_is_tidied() {
        assert_eq!(
            clean_text(" How do I purify water?\n"),
            "How do I purify water?"
        );
        assert_eq!(clean_text("[BLANK_AUDIO]"), "");
        assert_eq!(clean_text(" (wind blowing) "), "");
        assert_eq!(
            clean_text("[Music] What is a  tourniquet? [BLANK_AUDIO]"),
            "What is a tourniquet?"
        );
        assert_eq!(
            clean_text("Take ibuprofen (Advil) with food"),
            "Take ibuprofen (Advil) with food"
        );
    }
}
