//! Page text through lopdf, decoding every string with its font's encoding —
//! above all the ToUnicode CMap (bfchar, bfrange) that turns the glyph ids of a
//! Type0/Identity-H font back into text. That is how Korean PDFs from word
//! processors carry their text, and the byte scanner in this module reads those
//! glyph ids as junk. lopdf also reads compressed object streams, which the
//! scanner cannot see into.
//!
//! A CID font WITHOUT a ToUnicode map has no recoverable text: its strings are
//! skipped (the page reads as having less or no text) instead of being decoded
//! through a one-byte fallback into junk.
//!
//! Not on wasm: lopdf pulls in getrandom, which needs a JS shim there; the web
//! build keeps the byte scanner.

use std::collections::BTreeMap;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Encoding, Object};

/// Every page's text in page-tree order (the order the importer numbers pages
/// in), or `None` when lopdf cannot read the file (the caller falls back to the
/// byte scanner).
pub(super) fn pages_text(pdf_bytes: &[u8]) -> Option<Vec<String>> {
    let document = Document::load_mem(pdf_bytes).ok()?;
    Some(
        document
            .get_pages()
            .values()
            .map(|&page_id| page_text(&document, page_id).unwrap_or_default())
            .collect(),
    )
}

/// One page's text (1-based page-tree number); `None` when lopdf cannot read
/// the file. Reads only that page's content, not the whole document's.
pub(super) fn one_page_text(pdf_bytes: &[u8], page_number: u32) -> Option<Option<String>> {
    let document = Document::load_mem(pdf_bytes).ok()?;
    Some(
        document
            .get_pages()
            .get(&page_number)
            .map(|&page_id| page_text(&document, page_id).unwrap_or_default()),
    )
}

fn page_text(document: &Document, page_id: lopdf::ObjectId) -> Option<String> {
    let encodings: BTreeMap<Vec<u8>, Option<Encoding>> = document
        .get_page_fonts(page_id)
        .ok()?
        .into_iter()
        .map(|(name, font)| (name, font_encoding(document, font)))
        .collect();
    let content = Content::decode(&document.get_page_content(page_id).ok()?).ok()?;

    let mut text = String::new();
    let mut encoding: Option<&Encoding> = None;
    for operation in &content.operations {
        match operation.operator.as_str() {
            "Tf" => {
                encoding = operation
                    .operands
                    .first()
                    .and_then(|font| font.as_name().ok())
                    .and_then(|font| encodings.get(font))
                    .and_then(Option::as_ref);
            }
            "Tj" | "TJ" => push_strings(&mut text, encoding, &operation.operands),
            "'" => {
                newline(&mut text);
                push_strings(&mut text, encoding, &operation.operands);
            }
            "\"" => {
                newline(&mut text);
                push_strings(&mut text, encoding, operation.operands.get(2..).unwrap_or_default());
            }
            // A move along the same baseline is the next word (word processors
            // place each word with its own Td); only a move down is a new line.
            "Td" | "TD" if moves_along_the_line(&operation.operands) => space(&mut text),
            "T*" | "Td" | "TD" | "ET" => newline(&mut text),
            _ => {}
        }
    }
    Some(text)
}

/// The font's encoding, or `None` when its strings cannot become text: a CID
/// (Type0) font with no ToUnicode map carries glyph ids only.
fn font_encoding<'a>(document: &'a Document, font: &'a Dictionary) -> Option<Encoding<'a>> {
    let is_cid = font.get(b"Subtype").and_then(Object::as_name).is_ok_and(|subtype| subtype == b"Type0");
    let has_to_unicode = font.get_deref(b"ToUnicode", document).and_then(Object::as_stream).is_ok();
    if is_cid && !has_to_unicode {
        return None;
    }
    match font.get_font_encoding(document).ok()? {
        // lopdf falls back to a one-byte encoding when it cannot parse the map;
        // for two-byte glyph ids that is junk, so a CID font then has no text.
        Encoding::OneByteEncoding(_) if is_cid => None,
        encoding => Some(encoding),
    }
}

/// Strings of a Tj/TJ/'/" operand list, decoded. In a TJ array a large
/// negative adjustment is a word gap, so it becomes a space.
fn push_strings(text: &mut String, encoding: Option<&Encoding>, operands: &[Object]) {
    let Some(encoding) = encoding else {
        return;
    };
    for operand in operands {
        match operand {
            Object::String(bytes, _) => {
                if let Ok(decoded) = encoding.bytes_to_string(bytes) {
                    text.push_str(&decoded);
                }
            }
            Object::Array(items) => {
                for item in items {
                    match item {
                        Object::String(bytes, _) => {
                            if let Ok(decoded) = encoding.bytes_to_string(bytes) {
                                text.push_str(&decoded);
                            }
                        }
                        // ponytail: fixed threshold (thousandths of an em); tune if
                        // words run together or split in real PDFs.
                        Object::Integer(gap) if *gap < -200 => text.push(' '),
                        Object::Real(gap) if *gap < -200.0 => text.push(' '),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// `tx ty Td` with `ty` 0: the text position moves sideways only.
fn moves_along_the_line(operands: &[Object]) -> bool {
    operands.get(1).and_then(|ty| ty.as_float().ok()).is_some_and(|ty| ty == 0.0)
}

fn space(text: &mut String) {
    if !text.is_empty() && !text.ends_with([' ', '\n']) {
        text.push(' ');
    }
}

fn newline(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
}
