use std::fmt;

use serde::{Deserialize, Serialize};

use crate::storage::document_data::DocumentData;
use crate::storage::page_data::PageData;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PdfImportOptions {
    pub document_id: String,
    pub title: String,
    pub source_pdf_id: String,
    pub created_at: u64,
    pub default_width: f32,
    pub default_height: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PdfImportError {
    EmptyInput,
    NotPdf,
}

impl fmt::Display for PdfImportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(formatter, "PDF input is empty"),
            Self::NotPdf => write!(formatter, "input is not a PDF document"),
        }
    }
}

impl std::error::Error for PdfImportError {}

pub fn import_pdf_document(
    pdf_bytes: &[u8],
    options: PdfImportOptions,
) -> Result<DocumentData, PdfImportError> {
    if pdf_bytes.is_empty() {
        return Err(PdfImportError::EmptyInput);
    }
    if !pdf_bytes.starts_with(b"%PDF-") {
        return Err(PdfImportError::NotPdf);
    }

    let page_count = detect_page_count(pdf_bytes).max(1);
    let (width, height) = detect_media_box(pdf_bytes).unwrap_or((
        options.default_width.max(1.0),
        options.default_height.max(1.0),
    ));

    let mut document = DocumentData::new(
        options.document_id,
        options.title,
        width.max(1.0),
        height.max(1.0),
    );
    document.created_at = options.created_at;
    document.updated_at = options.created_at;
    document.source_pdf_id = Some(options.source_pdf_id.clone());
    document.pages.clear();

    for page_index in 0..page_count {
        let mut page = PageData::new(format!("page_{:03}", page_index + 1), width, height);
        page.template_id = Some("pdf".to_string());
        page.background = Some(format!(
            "pdf://{}#page={}",
            options.source_pdf_id,
            page_index + 1
        ));
        document.pages.push(page);
    }

    Ok(document)
}

fn detect_page_count(pdf_bytes: &[u8]) -> usize {
    let mut count = 0;
    let mut cursor = 0;
    while let Some(index) = find_bytes(pdf_bytes, b"/Type", cursor) {
        let tail = &pdf_bytes[index..pdf_bytes.len().min(index + 48)];
        if contains_bytes(tail, b"/Page") && !contains_bytes(tail, b"/Pages") {
            count += 1;
        }
        cursor = index + b"/Type".len();
    }
    count
}

fn detect_media_box(pdf_bytes: &[u8]) -> Option<(f32, f32)> {
    let index = find_bytes(pdf_bytes, b"/MediaBox", 0)?;
    let tail = &pdf_bytes[index..pdf_bytes.len().min(index + 180)];
    let start = tail.iter().position(|byte| *byte == b'[')?;
    let end = tail[start..].iter().position(|byte| *byte == b']')? + start;
    let values: Vec<f32> = std::str::from_utf8(&tail[start + 1..end])
        .ok()?
        .split(|ch: char| ch.is_ascii_whitespace())
        .filter_map(|part| part.parse::<f32>().ok())
        .collect();
    if values.len() < 4 {
        return None;
    }
    let width = (values[2] - values[0]).abs();
    let height = (values[3] - values[1]).abs();
    if width > 0.0 && height > 0.0 {
        Some((width, height))
    } else {
        None
    }
}

/// Shared byte-substring search for the PDF parsers. Returns the absolute index
/// of `needle` in `haystack` at or after `from`, guarding against empty needles
/// (which would otherwise panic via `windows(0)`).
pub(crate) fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from >= haystack.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|index| index + from)
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    find_bytes(haystack, needle, 0).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_pdf_pages_as_document_pages() {
        let bytes = br#"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >> endobj
3 0 obj << /Type /Page /MediaBox [0 0 612 792] >> endobj
4 0 obj << /Type /Page /MediaBox [0 0 612 792] >> endobj
"#;
        let document = import_pdf_document(
            bytes,
            PdfImportOptions {
                document_id: "doc_pdf".to_string(),
                title: "Imported".to_string(),
                source_pdf_id: "pdf_1".to_string(),
                created_at: 10,
                default_width: 720.0,
                default_height: 960.0,
            },
        )
        .expect("valid pdf imports");

        assert_eq!(document.pages.len(), 2);
        assert_eq!(document.source_pdf_id.as_deref(), Some("pdf_1"));
        assert_eq!(document.pages[0].template_id.as_deref(), Some("pdf"));
        assert_eq!(document.pages[0].width, 612.0);
        assert_eq!(document.pages[0].height, 792.0);
    }
}
