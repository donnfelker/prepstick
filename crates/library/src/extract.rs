//! Text extraction for user documents: PDF (via pdf-extract), .txt, and .md.

use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};

/// File extensions `add_document` accepts (lowercase, no dot).
pub const SUPPORTED_EXTENSIONS: &[&str] = &["pdf", "txt", "md", "markdown"];

/// Is this file name one `add_document` can index?
pub fn is_supported(file_name: &str) -> bool {
    extension(file_name).is_some_and(|e| SUPPORTED_EXTENSIONS.contains(&e.as_str()))
}

fn extension(file_name: &str) -> Option<String> {
    Path::new(file_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
}

/// Extract plain text from a document. Errors carry a message fit to show the user.
pub fn extract_text(path: &Path) -> Result<String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let ext = extension(&name).unwrap_or_default();
    let text = match ext.as_str() {
        "pdf" => extract_pdf(path, &name)?,
        "txt" | "md" | "markdown" => {
            let bytes = std::fs::read(path).with_context(|| format!("could not read {name}"))?;
            decode_text(&bytes)
        }
        _ => bail!("{name} is not a supported file type. Add a PDF, .txt, or .md file."),
    };
    let text = normalize(&text);
    if text.trim().is_empty() {
        if ext == "pdf" {
            bail!("No text found in {name}. It may be a scanned PDF, which has no text to search.");
        }
        bail!("{name} is empty.");
    }
    Ok(text)
}

fn extract_pdf(path: &Path, name: &str) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("could not read {name}"))?;
    // pdf-extract can panic on malformed files; treat a panic like any other failure.
    let result = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(&bytes));
    match result {
        Ok(Ok(text)) => Ok(text),
        Ok(Err(e)) => Err(anyhow!("Could not read text from the PDF {name}: {e}")),
        Err(_) => Err(anyhow!(
            "Could not read text from the PDF {name}. The file may be damaged or use an unsupported format."
        )),
    }
}

/// UTF-8 (with or without BOM) or UTF-16 with a BOM; invalid bytes become U+FFFD.
fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes(*c)
                } else {
                    u16::from_be_bytes(*c)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Normalize line endings, page breaks, and runs of blank lines.
fn normalize(text: &str) -> String {
    let t = crate::schema::normalize_text(text)
        .replace("\r\n", "\n")
        .replace(['\r', '\u{c}'], "\n")
        .replace('\0', "");
    let mut out = String::with_capacity(t.len());
    let mut blank_run = 0;
    for line in t.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank_run += 1;
            if blank_run == 1 {
                out.push('\n');
            }
        } else {
            blank_run = 0;
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_types() {
        assert!(is_supported("a.PDF"));
        assert!(is_supported("notes.md"));
        assert!(is_supported("x.txt"));
        assert!(!is_supported("x.docx"));
        assert!(!is_supported("README"));
    }

    #[test]
    fn decodes_boms() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFhi"), "hi");
        assert_eq!(decode_text(&[0xFF, 0xFE, b'h', 0, b'i', 0]), "hi");
        assert_eq!(decode_text(b"caf\xC3\xA9"), "café");
    }

    #[test]
    fn normalizes_blank_runs() {
        assert_eq!(normalize("a\r\n\r\n\r\n\u{c}b  \n"), "a\n\nb");
    }

    #[test]
    fn bad_pdf_is_a_clear_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("broken.pdf");
        std::fs::write(&p, b"%PDF-1.4 this is not really a pdf").unwrap();
        let err = extract_text(&p).unwrap_err().to_string();
        assert!(err.contains("broken.pdf"), "{err}");
    }

    #[test]
    fn empty_text_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("empty.txt");
        std::fs::write(&p, b"  \n\n").unwrap();
        assert!(extract_text(&p).unwrap_err().to_string().contains("empty"));
    }
}
