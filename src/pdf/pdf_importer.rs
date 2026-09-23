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

    let fallback = (
        options.default_width.max(1.0),
        options.default_height.max(1.0),
    );
    // Per-page VISUAL geometry: (width, height) already rotation-swapped so they match
    // pdf.js getViewport and the on-screen page box, plus the raw rotation for export.
    let geometry = detect_page_geometry(pdf_bytes, fallback);
    build_document(options, fallback, geometry)
}

/// One page's raw `/MediaBox` size and effective `/Rotate`, as a host with a
/// real PDF parser reads them off the page tree.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfPageGeometry {
    pub width: f32,
    pub height: f32,
    pub rotation: f32,
}

/// `import_pdf_document` with the page list supplied by the host instead of the
/// byte scan below. The scan cannot see page dictionaries inside compressed
/// object streams (common in OCR'd or re-saved PDFs), where it found no pages and
/// imported a single fallback page.
pub fn import_pdf_document_with_pages(
    pdf_bytes: &[u8],
    options: PdfImportOptions,
    pages: Vec<PdfPageGeometry>,
) -> Result<DocumentData, PdfImportError> {
    if pdf_bytes.is_empty() {
        return Err(PdfImportError::EmptyInput);
    }
    if !pdf_bytes.starts_with(b"%PDF-") {
        return Err(PdfImportError::NotPdf);
    }
    let fallback = (
        options.default_width.max(1.0),
        options.default_height.max(1.0),
    );
    let geometry = pages
        .into_iter()
        .map(|page| visual_geometry(page.width, page.height, page.rotation))
        .collect();
    build_document(options, fallback, geometry)
}

/// Rotation normalized to 0/90/180/270; on 90/270 width/height are swapped so
/// the stored dims are the displayed (viewport) dims.
fn visual_geometry(media_width: f32, media_height: f32, rotation: f32) -> (f32, f32, f32) {
    let rotation = ((rotation.round() as i32 % 360 + 360) % 360) as f32;
    let (width, height) = if rotation as i32 == 90 || rotation as i32 == 270 {
        (media_height, media_width)
    } else {
        (media_width, media_height)
    };
    (width.max(1.0), height.max(1.0), rotation)
}

fn build_document(
    options: PdfImportOptions,
    fallback: (f32, f32),
    mut geometry: Vec<(f32, f32, f32)>,
) -> Result<DocumentData, PdfImportError> {
    if geometry.is_empty() {
        geometry.push((fallback.0, fallback.1, 0.0));
    }
    let (doc_width, doc_height, _) = geometry[0];

    let mut document = DocumentData::new(
        options.document_id,
        options.title,
        doc_width.max(1.0),
        doc_height.max(1.0),
    );
    document.created_at = options.created_at;
    document.updated_at = options.created_at;
    document.source_pdf_id = Some(options.source_pdf_id.clone());
    document.pages.clear();

    for (page_index, (width, height, rotation)) in geometry.into_iter().enumerate() {
        let mut page = PageData::new(format!("page_{:03}", page_index + 1), width, height);
        page.rotation = rotation;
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

#[cfg(test)]
mod host_pages_tests {
    use super::{import_pdf_document_with_pages, PdfImportOptions, PdfPageGeometry};

    #[test]
    fn host_supplied_pages_replace_the_byte_scan() {
        // No `/Type /Page` marker anywhere: the scan would import one fallback page.
        let bytes = b"%PDF-1.5\n(pages live in an object stream)\n%%EOF".to_vec();
        let options = PdfImportOptions {
            document_id: "document_1".to_string(),
            title: "t".to_string(),
            source_pdf_id: "pdf_1".to_string(),
            created_at: 1,
            default_width: 720.0,
            default_height: 960.0,
        };
        let pages = vec![
            PdfPageGeometry { width: 612.0, height: 792.0, rotation: 0.0 },
            PdfPageGeometry { width: 612.0, height: 792.0, rotation: 90.0 },
            PdfPageGeometry { width: 200.0, height: 300.0, rotation: -90.0 },
        ];
        let document = import_pdf_document_with_pages(&bytes, options.clone(), pages).unwrap();
        let dims: Vec<(f32, f32, f32)> = document
            .pages
            .iter()
            .map(|page| (page.width, page.height, page.rotation))
            .collect();
        assert_eq!(
            dims,
            vec![(612.0, 792.0, 0.0), (792.0, 612.0, 90.0), (300.0, 200.0, 270.0)]
        );
        assert_eq!(document.pages[2].background.as_deref(), Some("pdf://pdf_1#page=3"));
        assert_eq!(super::import_pdf_document(&bytes, options).unwrap().pages.len(), 1);
    }
}

/// Per-page (visual_width, visual_height, rotation_degrees), one entry per `/Type
/// /Page` object in byte order. For each page the scanner reads that page's own
/// `/MediaBox` and `/Rotate` from the window up to the next page marker; a missing
/// value falls back to the document's first `/MediaBox` / the `/Pages` node's
/// `/Rotate` (an inheritance
/// approximation). Rotation is normalized to 0/90/180/270; on 90/270 the width/height
/// are swapped so the stored dims are the displayed (viewport) dims.
///
/// ponytail: naive byte-scan (no full PDF parse). Handles inline per-page MediaBox/
/// Rotate and inherited-from-first-page; object-stream / compressed page dicts stay
/// approximate. Upgrade path: a real parser only if fidelity ever demands it.
fn detect_page_geometry(pdf_bytes: &[u8], fallback: (f32, f32)) -> Vec<(f32, f32, f32)> {
    let mut markers = Vec::new();
    let mut cursor = 0;
    while let Some(index) = find_bytes(pdf_bytes, b"/Type", cursor) {
        let tail = &pdf_bytes[index..pdf_bytes.len().min(index + 48)];
        if contains_bytes(tail, b"/Page") && !contains_bytes(tail, b"/Pages") {
            markers.push(index);
        }
        cursor = index + b"/Type".len();
    }

    let first_media = media_box_in(pdf_bytes).unwrap_or(fallback);
    let parent_rotation = parent_rotation_in(pdf_bytes);
    let mut pages = Vec::with_capacity(markers.len());
    for (position, &start) in markers.iter().enumerate() {
        let end = markers
            .get(position + 1)
            .copied()
            .unwrap_or(pdf_bytes.len());
        let window = &pdf_bytes[start..end.min(pdf_bytes.len())];
        let (media_width, media_height) = media_box_in(window).unwrap_or(first_media);
        let rotation = rotation_in(window).unwrap_or(parent_rotation);
        let (width, height) = if rotation as i32 == 90 || rotation as i32 == 270 {
            (media_height, media_width)
        } else {
            (media_width, media_height)
        };
        pages.push((width.max(1.0), height.max(1.0), rotation));
    }
    pages
}

/// `/Rotate` on the page-tree root (`/Type /Pages`), which pages inherit when they
/// carry no `/Rotate` of their own. 0.0 when there is no `/Pages` node or no value.
fn parent_rotation_in(pdf_bytes: &[u8]) -> f32 {
    let mut cursor = 0;
    while let Some(index) = find_bytes(pdf_bytes, b"/Type", cursor) {
        // The value, not the key: `/Type /Catalog /Pages 2 0 R` also contains
        // `/Pages`, so require it right after `/Type`.
        let tail = &pdf_bytes[index + b"/Type".len()..pdf_bytes.len().min(index + 48)];
        if tail
            .iter()
            .position(|byte| !byte.is_ascii_whitespace())
            .is_some_and(|start| tail[start..].starts_with(b"/Pages"))
        {
            let end = find_bytes(pdf_bytes, b"/Type", index + b"/Type".len())
                .unwrap_or(pdf_bytes.len());
            return rotation_in(&pdf_bytes[index..end]).unwrap_or(0.0);
        }
        cursor = index + b"/Type".len();
    }
    0.0
}

/// First `/MediaBox [x0 y0 x1 y1]` in `bytes` as (width, height), or None.
fn media_box_in(bytes: &[u8]) -> Option<(f32, f32)> {
    let index = find_bytes(bytes, b"/MediaBox", 0)?;
    let tail = &bytes[index..bytes.len().min(index + 180)];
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

/// First `/Rotate N` in `bytes`, normalized to 0/90/180/270, or None.
fn rotation_in(bytes: &[u8]) -> Option<f32> {
    let index = find_bytes(bytes, b"/Rotate", 0)?;
    let tail = &bytes[index + b"/Rotate".len()..bytes.len().min(index + b"/Rotate".len() + 12)];
    let digits: String = std::str::from_utf8(tail)
        .ok()?
        .trim_start()
        .chars()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '-')
        .collect();
    let raw: i32 = digits.parse().ok()?;
    Some(raw.rem_euclid(360) as f32)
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

    fn options() -> PdfImportOptions {
        PdfImportOptions {
            document_id: "doc_pdf".to_string(),
            title: "Imported".to_string(),
            source_pdf_id: "pdf_1".to_string(),
            created_at: 10,
            default_width: 720.0,
            default_height: 960.0,
        }
    }

    #[test]
    fn rejects_empty_and_non_pdf_input() {
        assert_eq!(
            import_pdf_document(&[], options()),
            Err(PdfImportError::EmptyInput)
        );
        assert_eq!(
            import_pdf_document(b"not a pdf", options()),
            Err(PdfImportError::NotPdf)
        );
    }

    // Mixed-size PDFs must import each page at its OWN MediaBox, not page 1's.
    #[test]
    fn imports_per_page_media_box_sizes() {
        let bytes = br#"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >> endobj
3 0 obj << /Type /Page /MediaBox [0 0 612 792] >> endobj
4 0 obj << /Type /Page /MediaBox [0 0 200 300] >> endobj
"#;
        let document = import_pdf_document(bytes, options()).expect("valid pdf imports");
        assert_eq!(document.pages.len(), 2);
        assert_eq!(
            (document.pages[0].width, document.pages[0].height),
            (612.0, 792.0)
        );
        assert_eq!(
            (document.pages[1].width, document.pages[1].height),
            (200.0, 300.0)
        );
    }

    // /Rotate 90 and 270 swap to VISUAL dims (matching pdf.js getViewport + the on-
    // screen page box); 180 keeps dims. Rotation is stored per page for export.
    #[test]
    fn imports_page_rotation_and_swaps_visual_dims() {
        let bytes = br#"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Count 3 /Kids [3 0 R 4 0 R 5 0 R] >> endobj
3 0 obj << /Type /Page /MediaBox [0 0 612 792] /Rotate 90 >> endobj
4 0 obj << /Type /Page /MediaBox [0 0 612 792] /Rotate 180 >> endobj
5 0 obj << /Type /Page /MediaBox [0 0 612 792] /Rotate 270 >> endobj
"#;
        let document = import_pdf_document(bytes, options()).expect("valid pdf imports");
        assert_eq!(document.pages.len(), 3);
        assert_eq!(
            (
                document.pages[0].width,
                document.pages[0].height,
                document.pages[0].rotation
            ),
            (792.0, 612.0, 90.0)
        );
        assert_eq!(
            (
                document.pages[1].width,
                document.pages[1].height,
                document.pages[1].rotation
            ),
            (612.0, 792.0, 180.0)
        );
        assert_eq!(
            (
                document.pages[2].width,
                document.pages[2].height,
                document.pages[2].rotation
            ),
            (792.0, 612.0, 270.0)
        );
    }

    #[test]
    fn inherits_rotation_from_pages_parent() {
        let bytes = br#"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Count 2 /Rotate 90 /Kids [3 0 R 4 0 R] >> endobj
3 0 obj << /Type /Page /MediaBox [0 0 200 300] >> endobj
4 0 obj << /Type /Page /MediaBox [0 0 200 300] >> endobj
"#;
        let document = import_pdf_document(bytes, options()).expect("valid pdf imports");
        assert_eq!(document.pages.len(), 2);
        for page in &document.pages {
            assert_eq!((page.width, page.height, page.rotation), (300.0, 200.0, 90.0));
        }

        // An inline `/Rotate 0` on a page overrides the inherited 90.
        let bytes = br#"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Count 2 /Rotate 90 /Kids [3 0 R 4 0 R] >> endobj
3 0 obj << /Type /Page /MediaBox [0 0 200 300] >> endobj
4 0 obj << /Type /Page /MediaBox [0 0 200 300] /Rotate 0 >> endobj
"#;
        let document = import_pdf_document(bytes, options()).expect("valid pdf imports");
        assert_eq!(
            (
                document.pages[0].width,
                document.pages[0].height,
                document.pages[0].rotation
            ),
            (300.0, 200.0, 90.0)
        );
        assert_eq!(
            (
                document.pages[1].width,
                document.pages[1].height,
                document.pages[1].rotation
            ),
            (200.0, 300.0, 0.0)
        );
    }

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
