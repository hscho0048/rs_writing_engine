use std::collections::HashMap;

use super::content_scanner::extract_text_from_content;
use super::object_parser::{
    decoded_stream_for_object, is_page_object, page_content_refs, parse_indirect_objects,
};
use super::string_decoder::{append_content_text, normalize_extracted_text};
use super::{PdfPageText, RawPdfObject};

pub fn extract_pdf_text_pages(pdf_bytes: &[u8]) -> Vec<PdfPageText> {
    if !pdf_bytes.starts_with(b"%PDF-") {
        return Vec::new();
    }

    let objects = parse_indirect_objects(pdf_bytes);
    if objects.is_empty() {
        return Vec::new();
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

    pages
        .into_iter()
        .enumerate()
        .filter_map(|(index, page)| {
            let text = extract_page_text(page, &object_map);
            (!text.is_empty()).then_some(PdfPageText {
                page_number: index + 1,
                text,
            })
        })
        .collect()
}

pub fn extract_pdf_page_text(pdf_bytes: &[u8], page_number: usize) -> Option<String> {
    if page_number == 0 || !pdf_bytes.starts_with(b"%PDF-") {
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

    let page = *pages.get(page_number - 1)?;
    let text = extract_page_text(page, &object_map);
    (!text.is_empty()).then_some(text)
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
    normalize_extracted_text(&text)
}
