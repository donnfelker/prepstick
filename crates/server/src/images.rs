//! Chat photos. An upload is checked (JPEG, PNG, or WebP by its first bytes; HEIC and
//! anything else refused), turned upright from its EXIF orientation, flattened onto
//! white, shrunk so the longest side is at most [`MAX_SIDE`], and saved as a new JPEG
//! in `data/images/<chat id>/<image id>.jpg`. Re-encoding drops all metadata (EXIF,
//! GPS position). The engine gets the saved JPEG as a `data:` URL on loopback only.
//! See `docs/decisions/2026-11-14-chat-photos.md`.
//!
//! With the passphrase lock set, each file holds the JPEG sealed with the data key
//! (`vault::DataKey::seal`, bound to `img:<chat id>:<image id>`) instead of the JPEG, so
//! photos are encrypted like chat text (`docs/decisions/2026-11-14-encrypted-chats-and-notes.md`).

use std::io::Cursor;
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use base64::Engine as _;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbImage};
use serde::{Deserialize, Serialize};

use crate::error::ApiError;

/// Photos per message, at most.
pub const MAX_IMAGES: usize = 4;
/// One photo as uploaded (after base64 decoding), at most.
pub const MAX_IMAGE_BYTES: usize = 15 * 1024 * 1024;
/// Request body limit for sending a message with photos (base64 adds a third).
pub const SEND_BODY_LIMIT: usize = MAX_IMAGES * MAX_IMAGE_BYTES * 4 / 3 + 1024 * 1024;
/// Longest side of a stored photo, in pixels (`docs/decisions/2026-11-14-vision-projector.md`).
pub const MAX_SIDE: u32 = 1024;
const JPEG_QUALITY: u8 = 85;
/// Decoder limits: a small file that claims a huge size is refused from its header,
/// before any pixel is decoded (a few KB of PNG can claim gigabytes of pixels).
const MAX_DIMENSION: u32 = 12_000;
/// Pixels in one photo, at most (a 48 MP phone camera saves 12 MP by default).
pub const MAX_PIXELS: u64 = 40_000_000;
/// The decoder's own allocation cap: 40 MP of 8-bit RGBA is 160 MB.
const MAX_DECODE_ALLOC: u64 = 192 * 1024 * 1024;
const TOO_BIG: &str = "That photo is too big to read (over 40 megapixels or 12,000 pixels a side). Send a smaller copy.";

/// Photos are decoded one at a time across all requests, so several large uploads
/// at once cannot add up their decode memory. Take a permit before calling [`prepare`].
pub static DECODE_SLOT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// A stored photo, as listed on a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageRef {
    pub id: String,
    pub width: u32,
    pub height: u32,
}

/// One photo in a send request: base64, optionally as a `data:image/...;base64,` URL.
#[derive(Debug, Clone, Deserialize)]
pub struct ImageUpload {
    pub data: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Jpeg,
    Png,
    Webp,
}

fn unsupported(message: &str) -> ApiError {
    ApiError::new(
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "unsupported_type",
        message,
    )
}

fn too_large() -> ApiError {
    ApiError::new(
        StatusCode::PAYLOAD_TOO_LARGE,
        "too_large",
        "Photos can be up to 15 MB each.",
    )
}

/// The file type from its first bytes. HEIC (iPhone photos) gets its own message.
pub fn sniff(bytes: &[u8]) -> Result<Kind, ApiError> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok(Kind::Jpeg);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(Kind::Png);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(Kind::Webp);
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if [
            b"heic", b"heix", b"hevc", b"heim", b"heis", b"mif1", b"msf1", b"avif",
        ]
        .iter()
        .any(|b| brand == *b)
        {
            return Err(unsupported(
                "HEIC and AVIF photos cannot be read here. Send it as a JPEG, or pick it with the photo button, which converts it.",
            ));
        }
    }
    Err(unsupported("Photos must be JPEG, PNG, or WebP."))
}

/// Base64 (or a base64 `data:` URL) to bytes, with the size limit.
pub fn decode_upload(s: &str) -> Result<Vec<u8>, ApiError> {
    let raw = match s.split_once(";base64,") {
        Some((head, rest)) if head.starts_with("data:") => rest,
        _ => s,
    };
    let raw: String = raw.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if raw.len() / 4 * 3 > MAX_IMAGE_BYTES + 3 {
        return Err(too_large());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw.as_bytes())
        .map_err(|_| ApiError::bad_request("A photo is not valid base64."))?;
    if bytes.is_empty() {
        return Err(ApiError::bad_request("A photo is empty."));
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Pixels on white, as RGB (transparent PNG areas become white, not black).
fn flatten(img: DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = RgbImage::new(w, h);
    for (x, y, p) in rgba.enumerate_pixels() {
        let a = p[3] as u32;
        let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        out.put_pixel(x, y, image::Rgb([mix(p[0]), mix(p[1]), mix(p[2])]));
    }
    out
}

/// Check, orient, flatten, shrink, and re-encode one photo. Blocking (CPU work).
/// Returns the JPEG bytes and the stored size.
pub fn prepare(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), ApiError> {
    let kind = sniff(bytes)?;
    let format = match kind {
        Kind::Jpeg => image::ImageFormat::Jpeg,
        Kind::Png => image::ImageFormat::Png,
        Kind::Webp => image::ImageFormat::WebP,
    };
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let bad = |e: image::ImageError| match e {
        image::ImageError::Limits(_) => ApiError::bad_request(TOO_BIG),
        _ => ApiError::bad_request("That photo could not be read. The file may be damaged."),
    };
    let mut decoder = reader.into_decoder().map_err(bad)?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(ApiError::bad_request(TOO_BIG));
    }
    let orientation = decoder.orientation().map_err(bad)?;
    let mut img = DynamicImage::from_decoder(decoder).map_err(bad)?;
    if img.width() > MAX_SIDE || img.height() > MAX_SIDE {
        // Area averaging straight to the small size: no full-size float buffer.
        img = img.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    // After shrinking (the box is square, so the order does not change the size): a
    // turn of the full-size image would copy every pixel.
    img.apply_orientation(orientation);
    let rgb = flatten(img);
    let (w, h) = rgb.dimensions();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&rgb)
        .map_err(ApiError::internal)?;
    Ok((out, w, h))
}

/// Ids are 32 lowercase hex characters (chat ids and image ids both).
pub fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// `data/images/<chat id>`, or `None` for an id that is not a plain hex id.
pub fn chat_dir(data_dir: &Path, chat_id: &str) -> Option<PathBuf> {
    valid_id(chat_id).then(|| data_dir.join("images").join(chat_id))
}

pub fn image_path(data_dir: &Path, chat_id: &str, image_id: &str) -> Option<PathBuf> {
    if !valid_id(image_id) {
        return None;
    }
    Some(chat_dir(data_dir, chat_id)?.join(format!("{image_id}.jpg")))
}

fn seal_aad(chat_id: &str, image_id: &str) -> String {
    format!("img:{chat_id}:{image_id}")
}

/// A stored file holds a sealed photo (it starts with the vault prefix, never a JPEG).
fn is_sealed(bytes: &[u8]) -> bool {
    bytes.starts_with(crate::vault::PREFIX.as_bytes())
}

/// Write `bytes` with a temp file and a rename, so a crash never leaves half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().expect("image path has a folder");
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("photo");
    let tmp = dir.join(format!(".{name}.tmp"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// Save a photo: sealed with `key` when the lock is set, else the plain JPEG.
pub fn save(
    data_dir: &Path,
    chat_id: &str,
    image_id: &str,
    jpeg: &[u8],
    key: Option<&crate::vault::DataKey>,
) -> std::io::Result<()> {
    let path = image_path(data_dir, chat_id, image_id)
        .ok_or_else(|| std::io::Error::other("bad image id"))?;
    match key {
        Some(k) => write_atomic(&path, k.seal(&seal_aad(chat_id, image_id), jpeg).as_bytes()),
        None => write_atomic(&path, jpeg),
    }
}

/// Read a stored photo as JPEG bytes. A sealed file needs `key`.
pub fn load(
    data_dir: &Path,
    chat_id: &str,
    image_id: &str,
    key: Option<&crate::vault::DataKey>,
) -> std::io::Result<Vec<u8>> {
    let path = image_path(data_dir, chat_id, image_id)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "bad image id"))?;
    let bytes = std::fs::read(&path)?;
    if !is_sealed(&bytes) {
        return Ok(bytes);
    }
    let key = key.ok_or_else(|| std::io::Error::other("the photo is sealed and no key is set"))?;
    let text = std::str::from_utf8(&bytes).map_err(std::io::Error::other)?;
    key.open(&seal_aad(chat_id, image_id), text)
        .map(|b| b.to_vec())
        .map_err(|e| std::io::Error::other(format!("the photo did not open: {e}")))
}

/// Every stored photo as `(chat id, image id, path)`.
fn all_photos(data_dir: &Path) -> Vec<(String, String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(chats) = std::fs::read_dir(data_dir.join("images")) else {
        return out;
    };
    for chat in chats.flatten() {
        let chat_id = chat.file_name().to_string_lossy().to_string();
        if !valid_id(&chat_id) {
            continue;
        }
        let Ok(files) = std::fs::read_dir(chat.path()) else {
            continue;
        };
        for f in files.flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if let Some(id) = name.strip_suffix(".jpg")
                && valid_id(id)
            {
                out.push((chat_id.clone(), id.to_string(), f.path()));
            }
        }
    }
    out
}

/// Lock set (or unlocked after a stick was pulled mid-change): seal every plain photo.
/// Returns how many were sealed.
pub fn seal_all(data_dir: &Path, key: &crate::vault::DataKey) -> std::io::Result<usize> {
    let mut n = 0;
    for (chat, id, path) in all_photos(data_dir) {
        let bytes = std::fs::read(&path)?;
        if !is_sealed(&bytes) {
            save(data_dir, &chat, &id, &bytes, Some(key))?;
            n += 1;
        }
    }
    Ok(n)
}

/// Lock removed: store every sealed photo as a plain JPEG again. Returns how many.
pub fn unseal_all(data_dir: &Path, key: &crate::vault::DataKey) -> std::io::Result<usize> {
    let mut n = 0;
    for (chat, id, path) in all_photos(data_dir) {
        if is_sealed(&std::fs::read(&path)?) {
            let jpeg = load(data_dir, &chat, &id, Some(key))?;
            save(data_dir, &chat, &id, &jpeg, None)?;
            n += 1;
        }
    }
    Ok(n)
}

/// Remove one stored photo (no error when it is not there).
pub fn remove(data_dir: &Path, chat_id: &str, image_id: &str) {
    if let Some(path) = image_path(data_dir, chat_id, image_id)
        && let Err(e) = std::fs::remove_file(&path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("could not remove {}: {e}", path.display());
    }
}

/// Remove a chat's photo folder (no error when it has none).
pub fn delete_chat(data_dir: &Path, chat_id: &str) {
    if let Some(dir) = chat_dir(data_dir, chat_id)
        && dir.is_dir()
        && let Err(e) = std::fs::remove_dir_all(&dir)
    {
        tracing::warn!("could not remove {}: {e}", dir.display());
    }
}

/// A stored photo as a `data:` URL for the engine (`image_url` content part).
pub fn data_url(jpeg: &[u8]) -> String {
    format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(jpeg)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(img: &DynamicImage, format: image::ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    #[test]
    fn sniffs_types_and_refuses_heic() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap(), Kind::Jpeg);
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nxxxx").unwrap(), Kind::Png);
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 ").unwrap(), Kind::Webp);
        let heic = sniff(b"\0\0\0\x18ftypheic\0\0\0\0").unwrap_err();
        assert_eq!(heic.code, "unsupported_type");
        assert!(heic.message.contains("HEIC"));
        assert_eq!(sniff(b"GIF89a....").unwrap_err().code, "unsupported_type");
    }

    #[test]
    fn big_png_is_shrunk_flattened_and_jpeg() {
        let mut img = image::RgbaImage::new(3000, 1500);
        for p in img.pixels_mut() {
            *p = image::Rgba([0, 0, 0, 0]); // fully transparent black
        }
        let png = encode(&DynamicImage::ImageRgba8(img), image::ImageFormat::Png);
        let (jpeg, w, h) = prepare(&png).unwrap();
        assert_eq!((w, h), (1024, 512));
        assert_eq!(sniff(&jpeg).unwrap(), Kind::Jpeg);
        let back = image::load_from_memory(&jpeg).unwrap().to_rgb8();
        assert!(
            back.get_pixel(10, 10)[0] > 240,
            "transparent areas become white"
        );
    }

    #[test]
    fn small_photo_keeps_its_size() {
        let img = DynamicImage::ImageRgb8(RgbImage::new(640, 480));
        let jpg = encode(&img, image::ImageFormat::Jpeg);
        let (_, w, h) = prepare(&jpg).unwrap();
        assert_eq!((w, h), (640, 480));
    }

    #[test]
    fn damaged_and_oversized_uploads_are_refused() {
        assert_eq!(
            prepare(&[0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3])
                .unwrap_err()
                .code,
            "bad_request"
        );
        let huge = "A".repeat(MAX_IMAGE_BYTES / 3 * 4 + 400);
        assert_eq!(decode_upload(&huge).unwrap_err().code, "too_large");
        assert_eq!(
            decode_upload("not base64!").unwrap_err().code,
            "bad_request"
        );
        let url = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(b"abc")
        );
        assert_eq!(decode_upload(&url).unwrap(), b"abc");
    }

    /// A PNG with only a header that claims `w` x `h` pixels.
    fn png_header(w: u32, h: u32) -> Vec<u8> {
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        let mut body = b"IHDR".to_vec();
        body.extend_from_slice(&ihdr);
        let mut crc = crc32(&body).to_be_bytes().to_vec();
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        out.extend_from_slice(&13u32.to_be_bytes());
        out.extend_from_slice(&body);
        out.append(&mut crc);
        // An empty pixel chunk: the header reads, the pixels do not.
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(b"IDAT");
        out.extend_from_slice(&crc32(b"IDAT").to_be_bytes());
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }

    #[test]
    fn too_many_pixels_is_refused_from_the_header() {
        // Within the side limit, over the pixel limit: refused before decoding.
        for (w, h) in [(7_000, 7_000), (11_999, 11_999), (50_000, 50_000)] {
            let e = prepare(&png_header(w, h)).unwrap_err();
            assert_eq!(e.code, "bad_request", "{w}x{h}");
            assert_eq!(e.message, TOO_BIG, "{w}x{h}");
        }
        // Under the limit, a header alone is just a damaged file.
        let e = prepare(&png_header(6_000, 6_000)).unwrap_err();
        assert_ne!(e.message, TOO_BIG);
    }

    #[test]
    fn exif_turn_is_applied_after_shrinking() {
        // A tall image stays tall and fits the box.
        let img = DynamicImage::ImageRgb8(RgbImage::new(1200, 2400));
        let (_, w, h) = prepare(&encode(&img, image::ImageFormat::Png)).unwrap();
        assert_eq!((w, h), (512, 1024));
    }

    #[test]
    fn ids_and_paths_are_checked() {
        let dir = Path::new("/d");
        let id = "0123456789abcdef0123456789abcdef";
        assert!(image_path(dir, id, id).is_some());
        assert!(image_path(dir, "../etc", id).is_none());
        assert!(image_path(dir, id, "../../x").is_none());
        assert!(chat_dir(dir, &id.to_uppercase()).is_none());
    }
}
