use std::collections::HashMap;

use super::content_scanner::extract_text_from_content;
use super::object_parser::{
    decoded_stream_for_object, is_page_object, page_content_refs, parse_indirect_objects,
};
use super::string_decoder::{append_content_text, normalize_extracted_text};
use super::RawPdfObject;

pub fn extract_pdf_page_text(pdf_bytes: &[u8], page_number: usize) -> Option<String> {
    if page_number == 0 {
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(page) = super::font_aware::one_page_text(pdf_bytes, page_number as u32) {
        return page.map(|text| finish(&text)).filter(|text| !text.is_empty());
    }
    with_pages(pdf_bytes, |pages, object_map| {
        let page = *pages.get(page_number - 1)?;
        Some(finish(&scan_page_text(page, object_map)))
    })
    .flatten()
    .filter(|text| !text.is_empty())
}

/// The text of every page in page-tree order (the importer's page numbering),
/// empty string = no text, parsing the file once. Font-aware through lopdf
/// (ToUnicode maps, object streams); the byte scanner is the fallback for a
/// file lopdf cannot read, and the only reader on wasm.
pub fn extract_pdf_pages_text(pdf_bytes: &[u8]) -> Vec<String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(pages) = super::font_aware::pages_text(pdf_bytes) {
        return pages.iter().map(|text| finish(text)).collect();
    }
    with_pages(pdf_bytes, |pages, object_map| {
        pages
            .iter()
            .map(|page| finish(&scan_page_text(page, object_map)))
            .collect()
    })
    .unwrap_or_default()
}

/// Whitespace normalized; undecodable text reads as none.
fn finish(text: &str) -> String {
    let text = normalize_extracted_text(text);
    if looks_garbled(&text) {
        return String::new();
    }
    text.lines().map(join_spaced_glyphs).collect::<Vec<_>>().join("\n")
}

/// A line most of whose "words" are single characters was placed glyph by glyph
/// (design tools do that), so the spaces between them are positioning, not word
/// gaps: "면 접 이 론" becomes "면접이론", or no Korean word in it could be found
/// (PDF text is searched as written; plan §11.3-3). Spaces next to a longer
/// token stay.
pub(super) fn join_spaced_glyphs(line: &str) -> String {
    let tokens: Vec<&str> = line.split(' ').filter(|token| !token.is_empty()).collect();
    let single = |token: &str| token.chars().count() == 1;
    // ponytail: share threshold; a normal sentence has few one-letter words.
    if tokens.len() < 3 || tokens.iter().filter(|token| single(token)).count() * 10 < tokens.len() * 6 {
        return line.to_string();
    }
    let mut joined = String::with_capacity(line.len());
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 && !(single(tokens[index - 1]) && single(token)) {
            joined.push(' ');
        }
        joined.push_str(token);
    }
    joined
}

fn with_pages<T>(
    pdf_bytes: &[u8],
    read: impl FnOnce(&[&RawPdfObject], &HashMap<(u32, u16), &RawPdfObject>) -> T,
) -> Option<T> {
    if !pdf_bytes.starts_with(b"%PDF-") {
        return None;
    }

    let objects = parse_indirect_objects(pdf_bytes);
    if objects.is_empty() {
        return None;
    }

    let object_map: HashMap<(u32, u16), &RawPdfObject> = objects
        .iter()
        .map(|object| ((object.number, object.generation), object))
        .collect();
    let mut pages: Vec<&RawPdfObject> = objects
        .iter()
        .filter(|object| is_page_object(&object.body))
        .collect();
    pages.sort_by_key(|object| object.start);
    Some(read(&pages, &object_map))
}

/// The byte scanner's raw page text (no font awareness).
fn scan_page_text(
    page: &RawPdfObject,
    object_map: &HashMap<(u32, u16), &RawPdfObject>,
) -> String {
    let mut text = String::new();
    let content_refs = page_content_refs(&page.body);
    if content_refs.is_empty() {
        if let Some(stream) = decoded_stream_for_object(page) {
            append_content_text(&mut text, &extract_text_from_content(&stream));
        }
    } else {
        for reference in content_refs {
            if let Some(object) = object_map.get(&reference) {
                if let Some(stream) = decoded_stream_for_object(object) {
                    append_content_text(&mut text, &extract_text_from_content(&stream));
                }
            }
        }
    }
    text
}

/// Whether extracted text is mostly junk: glyph ids read as characters come out
/// as control characters, replacement or private-use characters. Indexing or
/// summarizing that is worse than no text (plan §10.2 #3).
pub fn looks_garbled(text: &str) -> bool {
    let (mut total, mut junk, mut words) = (0usize, 0usize, 0usize);
    for ch in text.chars().filter(|ch| !ch.is_whitespace()) {
        total += 1;
        if ch.is_control() || ch == '\u{FFFD}' || ('\u{E000}'..='\u{F8FF}').contains(&ch) {
            junk += 1;
        }
        if ch.is_alphanumeric() {
            words += 1;
        }
    }
    // ponytail: share thresholds. A real page has next to no junk, and even a
    // page of code or formulas is mostly letters and digits; a subset font
    // decoded without its map comes out as punctuation (`!"" #$%$`).
    total > 0 && (junk * 10 > total || words * 10 < total * 3)
}
