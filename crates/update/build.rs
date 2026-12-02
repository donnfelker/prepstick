//! Checks the update keys given at build time (`PREPSTICK_SIGNING_PUBKEYS`,
//! `PREPSTICK_LAUNCHER_KEYS`) so a bad or test key fails the build instead of shipping.
//! The keys themselves are embedded by `src/keys.rs` with `option_env!`.
//!
//! With `PREPSTICK_REQUIRE_UPDATE_KEYS=1` (release builds), a missing or empty list also
//! fails the build. Without keys the launcher cannot read update files, which is right for
//! dev builds and never right for a stick that is sold.

#[path = "src/keyspec.rs"]
#[allow(dead_code)]
mod keyspec;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/keyspec.rs");
    println!("cargo:rerun-if-env-changed={}", keyspec::REQUIRE_ENV);
    let require = std::env::var(keyspec::REQUIRE_ENV).is_ok_and(|v| v == "1");
    for var in [keyspec::SIGNING_ENV, keyspec::LAUNCHER_ENV] {
        println!("cargo:rerun-if-env-changed={var}");
        let text = std::env::var(var).unwrap_or_default();
        match keyspec::parse_list(&text) {
            Ok(keys) if keys.is_empty() && require => {
                panic!("{var} is empty, and {} is set", keyspec::REQUIRE_ENV)
            }
            Ok(_) => {}
            Err(e) => panic!("{var}: {e}"),
        }
    }
}
