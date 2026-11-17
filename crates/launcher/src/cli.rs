//! Command-line flags. The per-OS launchers normally pass none; `start-linux.sh`
//! passes `--stick-root` because it runs the binary from `~/.cache/prepstick/`.

use std::path::PathBuf;

use clap::Parser;
use prepstick_common::EngineBackend;

#[derive(Debug, Clone, Parser)]
#[command(name = "prepstick", version, about = "Starts Prep Stick")]
pub struct Cli {
    /// Stick root (the folder holding `models/manifest.json`). Found automatically when omitted.
    #[arg(long, value_name = "PATH")]
    pub stick_root: Option<PathBuf>,

    /// Do not open the browser.
    #[arg(long)]
    pub no_browser: bool,

    /// App server port. 0 picks a free port.
    #[arg(long, default_value_t = 0)]
    pub port: u16,

    /// Force one engine build: metal, vulkan, cuda, cpu-avx2, or cpu-baseline.
    #[arg(long, value_name = "SLUG", value_parser = parse_backend)]
    pub backend: Option<EngineBackend>,

    /// Model id from `models/manifest.json`, used instead of the saved choice.
    #[arg(long, value_name = "ID")]
    pub model: Option<String>,

    /// Log filter, e.g. `info`, `debug`, or `prepstick=debug,info`.
    #[arg(long, default_value = "info")]
    pub log_level: String,

    /// Apply an update file to the stick, then start Prep Stick. An older launcher runs
    /// the new launcher from the update file with `--apply <file> --stick-root <root>`;
    /// every future launcher must accept these two flags.
    #[arg(long, value_name = "FILE")]
    pub apply: Option<PathBuf>,

    /// Install Prep Stick from a full update file onto the empty drive at
    /// `--stick-root`, in the terminal, then exit (the digital edition). Started with no
    /// flags outside a stick and with a full update file beside it, the launcher shows
    /// the Install screen instead.
    #[arg(long, requires_all = ["stick_root", "install_file"], conflicts_with = "apply")]
    pub install: bool,

    /// With `--install`: the full update file.
    #[arg(value_name = "UPDATE_FILE", requires = "install")]
    pub install_file: Option<PathBuf>,

    /// With `--apply`: no Update screen. Apply in the terminal, agreeing to replace
    /// files one at a time when space is short, then exit.
    #[arg(long, requires = "apply")]
    pub yes: bool,
}

pub const ALL_BACKENDS: [EngineBackend; 5] = [
    EngineBackend::Metal,
    EngineBackend::Vulkan,
    EngineBackend::Cuda,
    EngineBackend::CpuAvx2,
    EngineBackend::CpuBaseline,
];

pub fn parse_backend(s: &str) -> Result<EngineBackend, String> {
    ALL_BACKENDS
        .into_iter()
        .find(|b| b.slug() == s)
        .ok_or_else(|| {
            let names: Vec<_> = ALL_BACKENDS.iter().map(|b| b.slug()).collect();
            format!("unknown backend {s:?}; use one of {}", names.join(", "))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flags() {
        let cli = Cli::try_parse_from([
            "prepstick",
            "--stick-root",
            "/media/PREPSTICK",
            "--no-browser",
            "--port",
            "8080",
            "--backend",
            "cpu-avx2",
            "--model",
            "qwen",
        ])
        .unwrap();
        assert_eq!(cli.stick_root.unwrap(), PathBuf::from("/media/PREPSTICK"));
        assert!(cli.no_browser);
        assert_eq!(cli.port, 8080);
        assert_eq!(cli.backend, Some(EngineBackend::CpuAvx2));
        assert_eq!(cli.model.as_deref(), Some("qwen"));
    }

    #[test]
    fn defaults_and_bad_backend() {
        let cli = Cli::try_parse_from(["prepstick"]).unwrap();
        assert_eq!(cli.port, 0);
        assert!(!cli.no_browser);
        assert!(cli.backend.is_none());
        assert!(cli.apply.is_none());
        assert!(!cli.yes);
        assert!(Cli::try_parse_from(["prepstick", "--backend", "opencl"]).is_err());
        assert!(
            Cli::try_parse_from(["prepstick", "--yes"]).is_err(),
            "--yes needs --apply"
        );
        let cli = Cli::try_parse_from(["prepstick", "--apply", "f", "--yes"]).unwrap();
        assert!(cli.yes);
    }

    #[test]
    fn parses_install() {
        let cli = Cli::try_parse_from([
            "prepstick",
            "--install",
            "--stick-root",
            "E:\\",
            "PrepStick-1.7.0.prepstick-update",
        ])
        .unwrap();
        assert!(cli.install);
        assert_eq!(
            cli.install_file.unwrap(),
            PathBuf::from("PrepStick-1.7.0.prepstick-update")
        );
        assert!(Cli::try_parse_from(["prepstick", "--install", "f"]).is_err());
        assert!(Cli::try_parse_from(["prepstick", "--install", "--stick-root", "E:"]).is_err());
        assert!(Cli::try_parse_from(["prepstick", "f"]).is_err());
        assert!(!Cli::try_parse_from(["prepstick"]).unwrap().install);
    }

    #[test]
    fn parses_the_hand_off_contract() {
        // The exact flags prepstick_update::hand_off passes to the new launcher.
        let cli = Cli::try_parse_from([
            "prepstick",
            "--apply",
            "/Users/me/Downloads/PrepStick-1.7.0.prepstick-update",
            "--stick-root",
            "/Volumes/PREPSTICK",
        ])
        .unwrap();
        assert_eq!(
            cli.apply.unwrap(),
            PathBuf::from("/Users/me/Downloads/PrepStick-1.7.0.prepstick-update")
        );
        assert_eq!(cli.stick_root.unwrap(), PathBuf::from("/Volumes/PREPSTICK"));
    }
}
