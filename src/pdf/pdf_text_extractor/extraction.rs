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
    with_pages(pdf_bytes, |pages, object_map| {
        let page = *pages.get(page_number - 1)?;
        let text = extract_page_text(page, object_map);
        (!text.is_empty()).then_some(text)
    })
    .flatten()
}

/// The text of every page, in the same order `extract_pdf_page_text` numbers
/// them (empty string = no text), parsing the file once. Import uses it to index
/// a whole PDF without the per-page call's reparse.
pub fn extract_pdf_pages_text(pdf_bytes: &[u8]) -> Vec<String> {
    with_pages(pdf_bytes, |pages, object_map| {
        pages
            .iter()
            .map(|page| extract_page_text(page, object_map))
            .collect()
    })
    .unwrap_or_default()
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

fn extract_page_text(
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
    let text = normalize_extracted_text(&text);
    // ponytail: undecodable text (glyph ids without ToUnicode) reads as no text;
    // pages stored as "" are not read again, so the ToUnicode fix must re-read them.
    if looks_garbled(&text) {
        return String::new();
    }
    text
}

/// Whether extracted text is mostly junk: glyph ids read as characters come out
/// as control characters, replacement or private-use characters. Indexing or
/// summarizing that is worse than no text (plan §10.2 #3).
pub fn looks_garbled(text: &str) -> bool {
    let (mut total, mut junk) = (0usize, 0usize);
    for ch in text.chars().filter(|ch| !ch.is_whitespace()) {
        total += 1;
        if ch.is_control() || ch == '\u{FFFD}' || ('\u{E000}'..='\u{F8FF}').contains(&ch) {
            junk += 1;
        }
    }
    // ponytail: share-of-junk threshold; a real page has next to none.
    total > 0 && junk * 10 > total
}
