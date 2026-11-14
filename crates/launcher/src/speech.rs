//! The speech engine for voice input: whisper.cpp `whisper-server`, on loopback only.
//! See `docs/decisions/2026-11-14-speech-sidecar-lockdown.md`.

// The on-demand supervisor that calls these lands with plan item B3.
#![allow(dead_code)]

use std::ffi::OsString;
use std::path::Path;

/// Threads for speech. Whisper base.en needs few; the chat model is idle while the user
/// talks, but the browser and the rest of the computer are not.
pub const MAX_SPEECH_THREADS: usize = 4;

/// How the speech engine runs on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechDevice {
    /// Metal on Apple Silicon (the macOS build is universal; Intel Macs use the CPU).
    Gpu,
    Cpu,
}

/// GPU only for the Apple Silicon slice of the macOS build. The Windows and Linux builds
/// are CPU builds (`scripts/fetch-speech.sh`).
pub fn device_for(os: &str, arch: &str) -> SpeechDevice {
    if os == "macos" && arch == "aarch64" {
        SpeechDevice::Gpu
    } else {
        SpeechDevice::Cpu
    }
}

pub fn threads_for(available: usize) -> usize {
    available.clamp(1, MAX_SPEECH_THREADS)
}

/// A random URL prefix for every whisper-server route. whisper-server has no API key and
/// answers any origin (`Access-Control-Allow-Origin: *`), so without the prefix any web
/// page in the browser could reach it on its loopback port. 128 random bits, as hex.
pub fn request_secret() -> String {
    let mut bytes = [0u8; 16];
    rand::fill(&mut bytes);
    format!("/{}", hex::encode(bytes))
}

/// whisper-server arguments (whisper.cpp b5454). Loopback only, routes under `secret`,
/// no static files, no ffmpeg (`--convert` runs a shell command; the app server converts
/// audio itself), English, no timestamps, non-speech tokens suppressed.
pub fn build_speech_args(
    model_path: &Path,
    port: u16,
    secret: &str,
    language: &str,
    device: SpeechDevice,
    threads: usize,
    engine_dir: &Path,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string().into(),
        "--model".into(),
        model_path.as_os_str().to_owned(),
        "--request-path".into(),
        secret.into(),
        // The default serves files from examples/server/public under the current folder.
        // A folder that does not exist turns static files off.
        "--public".into(),
        engine_dir.join("no-static-files").into_os_string(),
        "--language".into(),
        language.into(),
        "--threads".into(),
        threads.to_string().into(),
        "--no-timestamps".into(),
        "--suppress-nst".into(),
    ];
    if device == SpeechDevice::Cpu {
        args.push("--no-gpu".into());
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_are_locked_down() {
        let a = build_speech_args(
            Path::new("/stick/models/ggml-base.en.bin"),
            4321,
            "/abc",
            "en",
            SpeechDevice::Cpu,
            4,
            Path::new("/stick/bin/x/engine-speech"),
        );
        let s: Vec<String> = a.iter().map(|x| x.to_string_lossy().into_owned()).collect();
        let after = |flag: &str| s[s.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(after("--host"), "127.0.0.1");
        assert_eq!(after("--port"), "4321");
        assert_eq!(after("--request-path"), "/abc");
        assert_eq!(after("--language"), "en");
        assert!(after("--public").ends_with("no-static-files"));
        assert!(s.contains(&"--no-gpu".to_string()));
        assert!(!s.iter().any(|x| x == "--convert" || x == "--tmp-dir"));
        let gpu = build_speech_args(
            Path::new("m"),
            1,
            "/s",
            "en",
            SpeechDevice::Gpu,
            2,
            Path::new("."),
        );
        assert!(!gpu.iter().any(|x| x == "--no-gpu"));
    }

    #[test]
    fn secret_is_random_hex_path() {
        let a = request_secret();
        assert_eq!(a.len(), 33);
        assert!(a.starts_with('/'));
        assert!(a[1..].chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, request_secret());
    }

    #[test]
    fn device_and_threads() {
        assert_eq!(device_for("macos", "aarch64"), SpeechDevice::Gpu);
        assert_eq!(device_for("macos", "x86_64"), SpeechDevice::Cpu);
        assert_eq!(device_for("windows", "x86_64"), SpeechDevice::Cpu);
        assert_eq!(threads_for(16), 4);
        assert_eq!(threads_for(2), 2);
        assert_eq!(threads_for(0), 1);
    }
}
