//! Windows builds: embed an application manifest that asks for `asInvoker`, so
//! starting Prep Stick never shows an admin (UAC) prompt, and link the icon and
//! version info from `packaging/windows/prepstick.res`.
//!
//! The MSVC linker writes and embeds the manifest itself (`/MANIFEST:EMBED` plus
//! `/MANIFESTUAC`), so no resource compiler or extra crate is needed. The `.res` file
//! is precompiled and committed (`packaging/icons/make-icons.sh` regenerates it); both
//! `link.exe` and `lld-link` (cargo-xwin) accept a `.res` as a linker input. It holds no
//! manifest, so it does not clash with the linker's. On macOS and Linux targets this
//! script does nothing.

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" {
        return;
    }
    if target_env != "msvc" {
        println!(
            "cargo:warning=prepstick: no asInvoker manifest is embedded for the {target_env} target; ship the MSVC build"
        );
        return;
    }
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='asInvoker'");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    // Plain join, not canonicalize: on Windows that yields a `\\?\` path link.exe rejects.
    let res = manifest_dir
        .join("..")
        .join("..")
        .join("packaging")
        .join("windows")
        .join("prepstick.res");
    println!("cargo:rerun-if-changed={}", res.display());
    if res.is_file() {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!(
            "cargo:warning=prepstick: {} is missing; the exe gets no icon or version info",
            res.display()
        );
    }
}
