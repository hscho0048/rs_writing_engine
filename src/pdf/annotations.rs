//! PDF annotations (highlight / underline / note objects and their overlay drawing)
//! and the invisible OCR text layer. Split out of pdf_writer.rs.

use crate::geometry::Rect;
use crate::search::handwriting_index::HandwritingIndexEntry;
use crate::storage::page_data::PageData;

use super::pdf_annotation::{AnnotationData, AnnotationType};
use super::pdf_builder::PdfBuilder;
use super::pdf_writer::{page_point_to_pdf, parse_rgb, pdf_number, pdf_text_string};

pub(super) fn append_annotation_overlay(content: &mut String, page: &PageData, annotation: &AnnotationData) {
    let (red, green, blue) = parse_rgb(&annotation.style.color).unwrap_or((1.0, 0.85, 0.0));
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
    content.push_str(&format!(
        "BT\n/F1 {} Tf\n3 Tr\n1 0 0 1 {} {} Tm\n{} Tj\nET\n",
        pdf_number(font_size),
        pdf_number(x),
        pdf_number(y),
        pdf_text_string(&entry.text)
    ));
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
    let (red, green, blue) = parse_rgb(&annotation.style.color).unwrap_or((1.0, 0.85, 0.0));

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
