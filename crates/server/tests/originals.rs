//! Library originals and pictures against a running server with a real built index:
//! `/library/files/...` (types, ranges, path checks) and `/library/original/<id>`.

use std::path::Path;

use prepstick_common::{EngineState, HostInfo, StickPaths, Tier};
use prepstick_server::{AppConfig, RunningServer, ServerOptions};
use serde_json::Value;
use tokio::sync::{mpsc, watch};

const TOKEN: &str = "originals-token-789";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfake png body for the test";

fn write(dir: &Path, name: &str, bytes: &[u8]) {
    let p = dir.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
}

/// A built library at `stick/library` with one paged PDF article and one HTML page
/// with a picture. Returns the PDF bytes.
fn build_library(root: &Path) -> Vec<u8> {
    let src = root.join("src");
    write(
        &src,
        "pack.toml",
        b"id = \"mini\"\nname = \"Mini\"\ndate = \"2026-11-14\"\n",
    );
    let body = "Vent the canner for ten minutes before adding the weight. ".repeat(20);
    write(
        &src,
        "guide.md",
        format!(
            "---\nid: usda-guide\ntitle: Canning Guide\nsource_url: https://nchfp.uga.edu/guide.pdf\nlicense: public-domain\noriginal: originals/usda-guide.pdf\n---\n\n<!-- page 1 -->\n\n# Canning Guide\n\n{body}\n\n<!-- page 3 -->\n\n## Altitude\n\n{body}\n"
        )
        .as_bytes(),
    );
    let pdf: Vec<u8> = b"%PDF-1.4\n"
        .iter()
        .copied()
        .chain((0..4000u32).map(|i| (i % 251) as u8))
        .collect();
    write(&src, "originals/usda-guide.pdf", &pdf);
    write(
        &src,
        "water.md",
        b"---\nid: gov-water\ntitle: Water\nsource_url: https://www.ready.gov/water\nlicense: public-domain\n---\n\n# Water\n\nStore water.\n\n![A pot of boiling water](images/ready-gov-abc.png \"https://www.ready.gov/boil.png\")\n\nBoil water for one minute.\n",
    );
    write(&src, "images/ready-gov-abc.png", PNG);
    prepstick_library::build::build_library(&[src], &root.join("stick/library")).unwrap();
    pdf
}

struct H {
    _server: RunningServer,
    base: String,
    client: reqwest::Client,
    _dir: tempfile::TempDir,
    _engine: watch::Sender<EngineState>,
    _control: mpsc::Receiver<prepstick_common::ControlEvent>,
    pdf: Vec<u8>,
    stick: std::path::PathBuf,
}

impl H {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let pdf = build_library(dir.path());
        let stick = dir.path().join("stick");
        let (etx, erx) = watch::channel(EngineState::NoModel);
        let (ctx, crx) = mpsc::channel(8);
        let config = AppConfig {
            paths: StickPaths::new(&stick),
            data_dir: dir.path().join("data"),
            profile_warning: None,
            stick: Default::default(),
            session_token: TOKEN.into(),
            host: HostInfo::default(),
            host_tier: Tier::Standard,
            manifest: None,
            engine: erx,
            embedding: None,
            control: ctx,
            speech: None,
            port: 0,
        };
        let server = prepstick_server::start_with(config, ServerOptions::default())
            .await
            .unwrap();
        let base = format!("http://{}", server.addr);
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        Self {
            _server: server,
            base,
            client,
            _dir: dir,
            _engine: etx,
            _control: crx,
            pdf,
            stick,
        }
    }

    fn get(&self, path: &str) -> reqwest::RequestBuilder {
        self.client
            .get(format!("{}{path}", self.base))
            .header("X-Prepstick-Token", TOKEN)
    }
}

#[tokio::test]
async fn pdf_is_served_with_ranges_and_the_right_type() {
    let h = H::new().await;
    let url = "/library/files/mini/originals/usda-guide.pdf";
    let r = h.get(url).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.headers()["content-type"], "application/pdf");
    assert_eq!(r.headers()["accept-ranges"], "bytes");
    assert_eq!(
        r.headers()["content-disposition"],
        "inline; filename=\"usda-guide.pdf\""
    );
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    let etag = r.headers()["etag"].to_str().unwrap().to_string();
    assert_eq!(&r.bytes().await.unwrap()[..], &h.pdf[..]);

    let r = h
        .get(url)
        .header("Range", "bytes=100-199")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 206);
    assert_eq!(
        r.headers()["content-range"],
        format!("bytes 100-199/{}", h.pdf.len())
    );
    assert_eq!(&r.bytes().await.unwrap()[..], &h.pdf[100..200]);

    let r = h
        .get(url)
        .header("Range", format!("bytes={}-", h.pdf.len() + 5))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 416);

    let r = h
        .get(url)
        .header("If-None-Match", &etag)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 304);
}

#[tokio::test]
async fn pictures_are_served_as_images() {
    let h = H::new().await;
    let r = h
        .get("/library/files/mini/images/ready-gov-abc.png")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert_eq!(r.headers()["content-type"], "image/png");
    assert_eq!(&r.bytes().await.unwrap()[..], PNG);

    // The reader gets the picture with its passage, and the article's original.
    let a: Value = h
        .get("/api/library/articles/gov-water")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let img = &a["passages"][0]["images"][0];
    assert_eq!(img["path"], "images/ready-gov-abc.png");
    assert_eq!(img["alt"], "A pot of boiling water");
    assert_eq!(img["at"], 2);
    assert!(a.get("original").is_none());
    let g: Value = h
        .get("/api/library/articles/usda-guide")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(g["original"]["path"], "originals/usda-guide.pdf");
    assert_eq!(g["original"]["pack"], "mini");
    assert_eq!(g["original"]["kind"], "pdf");
    assert_eq!(g["passages"][0]["page"], 1);
}

#[tokio::test]
async fn bad_paths_and_types_are_refused() {
    let h = H::new().await;
    // A file in the pack folder that is not in originals/ or images/.
    write(
        &h.stick.join("library/packs/mini-2026-11-14"),
        "images/evil.svg",
        b"<svg onload=alert(1)>",
    );
    for path in [
        "/library/files/mini/water.md",
        "/library/files/mini/pack.toml",
        "/library/files/mini/images/evil.svg",
        "/library/files/mini/images/missing.png",
        "/library/files/mini/images/../water.md",
        "/library/files/mini/images/%2e%2e%2fwater.md",
        "/library/files/mini/originals/..%2fwater.md",
        "/library/files/other/originals/usda-guide.pdf",
        "/library/files/MINI/originals/usda-guide.pdf",
        "/library/files/mini/originals/sub/usda-guide.pdf",
    ] {
        let r = h.get(path).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 404, "{path}");
    }
    // A symlink inside images/ is not followed.
    #[cfg(unix)]
    {
        let images = h.stick.join("library/packs/mini-2026-11-14/images");
        std::os::unix::fs::symlink(h.stick.join("library/LICENSES.md"), images.join("link.png"))
            .unwrap();
        let r = h
            .get("/library/files/mini/images/link.png")
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 404);
    }
    // Without the session token or cookie: refused like everything else.
    let r = h
        .client
        .get(format!(
            "{}/library/files/mini/originals/usda-guide.pdf",
            h.base
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 401);
}

#[tokio::test]
async fn original_link_redirects_to_the_passage_page() {
    let h = H::new().await;
    let g: Value = h
        .get("/api/library/articles/usda-guide")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let passages = g["passages"].as_array().unwrap();
    let last = passages.last().unwrap();
    assert_eq!(last["page"], 3);
    let idx = last["index"].as_u64().unwrap();

    let r = h
        .get(&format!("/library/original/usda-guide?p={idx}"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 303);
    assert_eq!(
        r.headers()["location"],
        "/library/files/mini/originals/usda-guide.pdf#page=3"
    );
    let r = h.get("/library/original/usda-guide").send().await.unwrap();
    assert_eq!(
        r.headers()["location"],
        "/library/files/mini/originals/usda-guide.pdf"
    );
    // No original, or no such article: a plain page, not a redirect.
    for id in ["gov-water", "nope"] {
        let r = h
            .get(&format!("/library/original/{id}?p=0"))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 404, "{id}");
        assert!(
            r.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("text/html")
        );
    }
}
