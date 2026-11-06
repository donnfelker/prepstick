//! Windows builds: embed an application manifest that asks for `asInvoker`, so
//! starting Prep Stick never shows an admin (UAC) prompt.
//!
//! The MSVC linker writes and embeds the manifest itself (`/MANIFEST:EMBED` plus
//! `/MANIFESTUAC`), so no resource compiler or extra crate is needed. On macOS and
//! Linux targets this script does nothing.

use std::env;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" {
        return;
    }
    if target_env == "msvc" {
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='asInvoker'");
    } else {
        println!(
            "cargo:warning=prepstick: no asInvoker manifest is embedded for the {target_env} target; ship the MSVC build"
        );
    }
}
