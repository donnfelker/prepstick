//! Windows builds: embed an application manifest that asks for `asInvoker`, so
//! starting Prep Stick never shows an admin (UAC) prompt, and link the icon and
//! version info from `packaging/windows/prepstick.res`.
//!
//! The MSVC linker writes and embeds the manifest itself (`/MANIFEST:EMBED` plus
//! `/MANIFESTUAC`), so no resource compiler or extra crate is needed. The `.res` file
//! is precompiled and committed (`packaging/icons/make-icons.sh` regenerates it); both
//! `link.exe` and `lld-link` (cargo-xwin) accept a `.res` as a linker input. It holds no
//! manifest, so it does not clash with the linker's. On macOS and Linux targets this
//! script only sets `PREPSTICK_BUILD_DATE` (all targets get it).

use std::env;
use std::path::PathBuf;

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian (H. Hinnant's
/// `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `PREPSTICK_BUILD_DATE` (UTC `YYYY-MM-DD`): the stick's build date when the stick has
/// no `VERSION` file (dev runs). `SOURCE_DATE_EPOCH` wins for reproducible builds. The
/// date is set when this script runs, so an incremental dev build can carry an older one.
fn emit_build_date() {
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let secs = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        });
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    println!("cargo:rustc-env=PREPSTICK_BUILD_DATE={y:04}-{m:02}-{d:02}");
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    emit_build_date();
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
