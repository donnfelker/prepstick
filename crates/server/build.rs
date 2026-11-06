//! Make sure `ui/dist` exists so rust-embed always has a folder to embed.
//! The real UI comes from `cd ui && npm run build`.

use std::path::PathBuf;

fn main() {
    let dist = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui/dist");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", dist.display());
    if !dist.exists() {
        std::fs::create_dir_all(&dist).expect("create ui/dist");
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>Prep Stick</title></head>\n<body><p>The Prep Stick UI has not been built yet. Run <code>cd ui &amp;&amp; npm run build</code>.</p></body></html>\n",
        )
        .expect("write placeholder index.html");
    }
}
