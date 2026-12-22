//! PDF annotations (highlight / underline / note objects and their overlay drawing)
//! and the invisible OCR text layer. Split out of pdf_writer.rs.

use crate::geometry::Rect;
use crate::search::handwriting_index::HandwritingIndexEntry;
use crate::storage::page_data::PageData;

use super::pdf_annotation::{AnnotationData, AnnotationType};
use super::pdf_builder::PdfBuilder;
use super::pdf_writer::{page_point_to_pdf, pdf_number, pdf_text_string};
use std::fmt::Write as _;
use crate::render::color::parse as parse_color;

pub(super) fn append_annotation_overlay(content: &mut String, page: &PageData, annotation: &AnnotationData) {
    let (red, green, blue, _) =
        parse_color(&annotation.style.color).unwrap_or((1.0, 0.85, 0.0, 1.0));
    let rect = annotation.target_rect;
    let (x, y) = page_point_to_pdf(rect.x, rect.y + rect.height, page.height);
    let opacity_state = if matches!(
        annotation.annotation_type,
        AnnotationType::Highlight | AnnotationType::Underline | AnnotationType::Squiggly
    ) {
        "/GSHighlight"
    } else {
        "/GSTranslucent"
    };

    content.push_str(&format!(
        "q\n{opacity_state} gs\n{} {} {} RG\n{} w\n{} {} {} {} re\nS\nQ\n",
        pdf_number(red),
        pdf_number(green),
        pdf_number(blue),
        pdf_number(annotation.style.width.max(1.0)),
        pdf_number(x),
        pdf_number(y),
        pdf_number(rect.width),
        pdf_number(rect.height)
    ));
}

pub(super) fn append_invisible_text(content: &mut String, page: &PageData, entry: &HandwritingIndexEntry) {
    if entry.text.trim().is_empty() {
        return;
    }

    let rect = entry.bbox;
    let (x, y) = page_point_to_pdf(rect.x, rect.y + rect.height, page.height);
    let font_size = rect.height.clamp(6.0, 72.0);
    // The font's codes are UTF-16 code units (see `add_ocr_font`): no BOM.
    let mut codes = String::new();
    for unit in entry.text.encode_utf16() {
        let _ = write!(codes, "{unit:04X}");
    }
    // Stretched over the ink, so a reader's selection covers the written word.
    let natural = (codes.len() / 4) as f32 * font_size * OCR_GLYPH_WIDTH / 1000.0;
    let stretch = if rect.width > 0.0 {
        100.0 * rect.width / natural
    } else {
        100.0
    };
    content.push_str(&format!(
        "BT\n/F1 {} Tf\n3 Tr\n{} Tz\n1 0 0 1 {} {} Tm\n<{codes}> Tj\nET\n",
        pdf_number(font_size),
        pdf_number(stretch),
        pdf_number(x),
        pdf_number(y),
    ));
}

/// Advance of every glyph of the hidden font, in 1/1000 of the font size.
const OCR_GLYPH_WIDTH: f32 = 500.0;

/// The font of the hidden OCR text: Identity-H over UTF-16 code units, with a
/// `ToUnicode` map so search and copy read them back. Nothing is embedded — the
/// glyphs are never painted (`3 Tr`). Returns the Type0 font's object id.
pub(super) fn add_ocr_font(builder: &mut PdfBuilder) -> usize {
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    // A bfrange may only vary the low byte, and a block holds at most 100.
    // Surrogates (D8..DF) stay unmapped: readers then take the code unit itself
    // and the pair joins up, where a lone-surrogate mapping garbles it.
    let high_bytes: Vec<u32> = (0..256).filter(|high| !(0xD8..=0xDF).contains(high)).collect();
    for block in high_bytes.chunks(100) {
        let _ = writeln!(cmap, "{} beginbfrange", block.len());
        for high in block {
            let _ = writeln!(cmap, "<{high:02X}00> <{high:02X}FF> <{high:02X}00>");
        }
        cmap.push_str("endbfrange\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");

    let to_unicode = builder.add_stream(cmap.as_bytes());
    let descriptor = builder.add_object(
        "<< /Type /FontDescriptor /FontName /InkdeskOCR /Flags 4 /FontBBox [0 -200 500 800] \
         /ItalicAngle 0 /Ascent 800 /Descent -200 /CapHeight 700 /StemV 80 >>\n",
    );
    let descendant = builder.add_object(format!(
        "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /InkdeskOCR \
         /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
         /FontDescriptor {descriptor} 0 R /DW {OCR_GLYPH_WIDTH} /CIDToGIDMap /Identity >>\n"
    ));
    builder.add_object(format!(
        "<< /Type /Font /Subtype /Type0 /BaseFont /InkdeskOCR /Encoding /Identity-H \
         /DescendantFonts [{descendant} 0 R] /ToUnicode {to_unicode} 0 R >>\n"
    ))
}

pub(super) fn add_annotation_objects(builder: &mut PdfBuilder, page: &PageData) -> Vec<usize> {
    page.annotations
        .iter()
        .map(|annotation| builder.add_object(build_annotation_object(page, annotation)))
        .collect()
}

fn build_annotation_object(page: &PageData, annotation: &AnnotationData) -> String {
    let rect = pdf_rect(annotation.target_rect, page.height);
    let contents = annotation.content.as_deref().unwrap_or("");
    let (red, green, blue, _) =
        parse_color(&annotation.style.color).unwrap_or((1.0, 0.85, 0.0, 1.0));

    match annotation.annotation_type {
        AnnotationType::FreeText => format!(
            "<< /Type /Annot /Subtype /FreeText /Rect {rect} /Contents {} /C [{} {} {}] /F 4 >>\n",
            pdf_text_string(contents),
            pdf_number(red),
            pdf_number(green),
            pdf_number(blue)
        ),
        AnnotationType::Highlight | AnnotationType::Underline | AnnotationType::Squiggly => {
            let quad_points = pdf_quad_points(annotation.target_rect, page.height);
            format!(
                "<< /Type /Annot /Subtype /Highlight /Rect {rect} /QuadPoints {quad_points} /Contents {} /C [{} {} {}] /F 4 >>\n",
                pdf_text_string(contents),
                pdf_number(red),
                pdf_number(green),
                pdf_number(blue)
            )
        }
        _ => format!(
            "<< /Type /Annot /Subtype /Text /Rect {rect} /Contents {} /F 4 >>\n",
            pdf_text_string(contents)
        ),
    }
}

pub(super) fn annotation_refs(annotation_ids: &[usize]) -> String {
    if annotation_ids.is_empty() {
        return String::new();
    }

    let refs = annotation_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    format!(" /Annots [{refs}]")
}

fn pdf_rect(rect: Rect, page_height: f32) -> String {
    let (x1, y1) = page_point_to_pdf(rect.x, rect.y + rect.height, page_height);
    let (x2, y2) = page_point_to_pdf(rect.x + rect.width, rect.y, page_height);
    format!(
        "[{} {} {} {}]",
        pdf_number(x1),
        pdf_number(y1),
        pdf_number(x2),
        pdf_number(y2)
    )
}

fn pdf_quad_points(rect: Rect, page_height: f32) -> String {
    let (x1, y_top) = page_point_to_pdf(rect.x, rect.y, page_height);
    let (x2, _) = page_point_to_pdf(rect.x + rect.width, rect.y, page_height);
    let (_, y_bottom) = page_point_to_pdf(rect.x, rect.y + rect.height, page_height);
    format!(
        "[{} {} {} {} {} {} {} {}]",
        pdf_number(x1),
        pdf_number(y_top),
        pdf_number(x2),
        pdf_number(y_top),
        pdf_number(x1),
        pdf_number(y_bottom),
        pdf_number(x2),
        pdf_number(y_bottom)
    )
}
