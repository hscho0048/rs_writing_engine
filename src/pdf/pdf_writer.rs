use std::fmt;

use crate::geometry::Rect;
use crate::search::handwriting_index::HandwritingIndexEntry;
use crate::storage::document_data::DocumentData;
use crate::storage::page_data::PageData;
use crate::stroke::stroke::Stroke;
use crate::tool::tool_type::ToolType;

use super::pdf_annotation::{AnnotationData, AnnotationType};
use super::pdf_builder::PdfBuilder;
use super::pdf_export_model::PdfExportOptions;

#[derive(Clone, Debug, PartialEq)]
pub enum PdfExportError {
    EmptyDocument,
    InvalidPageSize {
        page_id: String,
        width: f32,
        height: f32,
    },
}

impl fmt::Display for PdfExportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyDocument => write!(formatter, "document has no exportable pages"),
            Self::InvalidPageSize {
                page_id,
                width,
                height,
            } => write!(
                formatter,
                "page {page_id} has invalid PDF size {width} x {height}"
            ),
        }
    }
}

impl std::error::Error for PdfExportError {}

pub fn export_document_to_pdf(
    document: &DocumentData,
    options: &PdfExportOptions,
    ocr_entries: &[HandwritingIndexEntry],
) -> Result<Vec<u8>, PdfExportError> {
    let mut pages: Vec<&PageData> = document
        .pages
        .iter()
        .filter(|page| !page.is_deleted)
        .collect();
    // Page-range export: keep only the selected 1-based visible page numbers.
    if let Some(selected) = &options.pages {
        pages = pages
            .into_iter()
            .enumerate()
            .filter(|(index, _)| selected.contains(&((index + 1) as u32)))
            .map(|(_, page)| page)
            .collect();
    }
    if pages.is_empty() {
        return Err(PdfExportError::EmptyDocument);
    }

    let mut builder = PdfBuilder::default();
    let catalog_id = builder.reserve_object();
    let pages_id = builder.reserve_object();
    let title = options.title.as_deref().unwrap_or(&document.title);
    let info_id = builder.add_object(format!(
        "<< /Title {} /Producer {} >>\n",
        pdf_text_string(title),
        pdf_text_string("writing_engine")
    ));

    let mut page_ids = Vec::with_capacity(pages.len());
    for page in pages {
        if page.width <= 0.0 || page.height <= 0.0 {
            return Err(PdfExportError::InvalidPageSize {
                page_id: page.page_id.clone(),
                width: page.width,
                height: page.height,
            });
        }

        let page_id = builder.reserve_object();
        let page_ocr_entries: Vec<&HandwritingIndexEntry> = ocr_entries
            .iter()
            .filter(|entry| entry.page_id == page.page_id)
            .collect();
        let content = build_page_content(page, options, &page_ocr_entries);
        let content_id = builder.add_stream(content.as_bytes());
        let annotation_ids = if options.include_annotations {
            add_annotation_objects(&mut builder, page)
        } else {
            Vec::new()
        };

        builder.set_object(
            page_id,
            format!(
                "<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 {} {}] /Resources {} /Contents {content_id} 0 R{} >>\n",
                pdf_number(page.width),
                pdf_number(page.height),
                page_resources(),
                annotation_refs(&annotation_ids)
            ),
        );
        page_ids.push(page_id);
    }

    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    builder.set_object(
        pages_id,
        format!(
            "<< /Type /Pages /Kids [{kids}] /Count {} >>\n",
            page_ids.len()
        ),
    );
    builder.set_object(
        catalog_id,
        format!("<< /Type /Catalog /Pages {pages_id} 0 R >>\n"),
    );

    Ok(builder.finish(catalog_id, Some(info_id)))
}

/// Content-stream comment that separates the background/template from the ink.
pub const INK_MARKER: &str = "% inkdesk:ink\n";

fn build_page_content(
    page: &PageData,
    options: &PdfExportOptions,
    ocr_entries: &[&HandwritingIndexEntry],
) -> String {
    let mut content = String::new();

    if options.include_background {
        append_background(&mut content, page);
        if let Some(template) = &options.template {
            append_template(&mut content, page, template);
        }
    }
    // The host splits the page content here to slot page images between the
    // background/template and the ink (pdf_overlay.rs); a `%` comment is inert
    // to every PDF reader.
    content.push_str(INK_MARKER);

    for stroke in &page.strokes {
        append_stroke(&mut content, page, stroke, options);
    }

    if options.include_annotations {
        for annotation in &page.annotations {
            append_annotation_overlay(&mut content, page, annotation);
        }
    }

    if options.include_ocr_text {
        for entry in ocr_entries {
            append_invisible_text(&mut content, page, entry);
        }
    }

    if content.is_empty() {
        content.push_str("q\nQ\n");
    }

    content
}

fn append_background(content: &mut String, page: &PageData) {
    let Some(background) = &page.background else {
        return;
    };
    let Some((red, green, blue)) = parse_rgb(background) else {
        return;
    };
    content.push_str(&format!(
        "q\n{} {} {} rg\n0 0 {} {} re\nf\nQ\n",
        pdf_number(red),
        pdf_number(green),
        pdf_number(blue),
        pdf_number(page.width),
        pdf_number(page.height)
    ));
}

/// Draw the frontend page template (grid / lined / eng) as faint vector lines,
/// mirroring `paintAiCapturePageBackground` so a PDF export of a plain note keeps
/// its ruling instead of coming out with strokes on blank white. PDF space is
/// y-up (origin bottom-left), so top-anchored rules are flipped via `page.height`.
/// Unknown ids (including a PDF-backed doc's `pdf`) draw nothing.
fn append_template(content: &mut String, page: &PageData, template: &str) {
    let (w, h) = (page.width, page.height);
    match template {
        "grid" | "dark" | "eng" => {
            content.push_str("q\n0.82 0.85 0.88 RG\n0.5 w\n");
            let mut x = 0.0_f32;
            while x <= w {
                content.push_str(&format!(
                    "{} 0 m {} {} l S\n",
                    pdf_number(x),
                    pdf_number(x),
                    pdf_number(h)
                ));
                x += 20.0;
            }
            let mut y = 0.0_f32;
            while y <= h {
                content.push_str(&format!(
                    "0 {} m {} {} l S\n",
                    pdf_number(y),
                    pdf_number(w),
                    pdf_number(y)
                ));
                y += 20.0;
            }
            content.push_str("Q\n");
        }
        "lined" => {
            content.push_str("q\n0.85 0.87 0.9 RG\n0.5 w\n");
            let mut top = 44.0_f32;
            while top <= h {
                let y = h - top;
                content.push_str(&format!(
                    "{} {} m {} {} l S\n",
                    pdf_number(44.0),
                    pdf_number(y),
                    pdf_number(w),
                    pdf_number(y)
                ));
                top += 28.0;
            }
            content.push_str("Q\n");
            content.push_str(&format!(
                "q\n0.9 0.62 0.62 RG\n0.5 w\n{} 0 m {} {} l S\nQ\n",
                pdf_number(52.0),
                pdf_number(52.0),
                pdf_number(h)
            ));
        }
        _ => {}
    }
    if template == "eng" {
        let bottom = h * 0.04;
        content.push_str(&format!(
            "q\n0.5 0.65 0.85 RG\n0.9 w\n{} {} m {} {} l S\n{} {} m {} {} l S\nQ\n",
            pdf_number(44.0),
            pdf_number(bottom),
            pdf_number(44.0),
            pdf_number(h * 0.97),
            pdf_number(44.0),
            pdf_number(bottom),
            pdf_number(w * 0.97),
            pdf_number(bottom)
        ));
    }
}

fn append_stroke(
    content: &mut String,
    page: &PageData,
    stroke: &Stroke,
    options: &PdfExportOptions,
) {
    if stroke.points.is_empty() {
        return;
    }
    // Typed text is a one-point anchor stroke: stroked, it printed as a dot the
    // size of the font. The host rasterizes text (system fonts, CJK included)
    // into a per-page overlay instead; see pdf_overlay.rs.
    if matches!(stroke.tool_type, ToolType::Text) {
        return;
    }

    let is_highlighter =
        matches!(stroke.tool_type, ToolType::Highlighter) || stroke.style.is_highlighter;
    if is_highlighter && !options.include_highlighter {
        return;
    }
    if !is_highlighter && !options.include_writing {
        return;
    }

    let (red, green, blue) = parse_rgb(&stroke.style.color).unwrap_or((0.0, 0.0, 0.0));
    let graphics_state = if is_highlighter {
        "/GSHighlight"
    } else if stroke.effective_opacity() < 0.99 {
        "/GSTranslucent"
    } else {
        "/GSNormal"
    };

    content.push_str("q\n");
    content.push_str(&format!(
        "{graphics_state} gs\n{} {} {} RG\n{} w\n1 J\n1 j\n",
        pdf_number(red),
        pdf_number(green),
        pdf_number(blue),
        pdf_number(stroke.style.width.max(0.1))
    ));

    let first = &stroke.points[0];
    let (x, y) = page_point_to_pdf(first.x, first.y, page.height);
    content.push_str(&format!("{} {} m\n", pdf_number(x), pdf_number(y)));

    if stroke.points.len() == 1 {
        content.push_str(&format!("{} {} l\n", pdf_number(x + 0.01), pdf_number(y)));
    } else {
        for point in stroke.points.iter().skip(1) {
            let (x, y) = page_point_to_pdf(point.x, point.y, page.height);
            content.push_str(&format!("{} {} l\n", pdf_number(x), pdf_number(y)));
        }
    }

    content.push_str("S\nQ\n");
}

fn append_annotation_overlay(content: &mut String, page: &PageData, annotation: &AnnotationData) {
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

fn append_invisible_text(content: &mut String, page: &PageData, entry: &HandwritingIndexEntry) {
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

fn add_annotation_objects(builder: &mut PdfBuilder, page: &PageData) -> Vec<usize> {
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

fn annotation_refs(annotation_ids: &[usize]) -> String {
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

fn page_resources() -> &'static str {
    "<< /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> /ExtGState << /GSNormal << /Type /ExtGState /CA 1 /ca 1 >> /GSTranslucent << /Type /ExtGState /CA 0.7 /ca 0.7 >> /GSHighlight << /Type /ExtGState /CA 0.45 /ca 0.45 /BM /Multiply >> >> >>"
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

fn page_point_to_pdf(x: f32, y: f32, page_height: f32) -> (f32, f32) {
    (x, page_height - y)
}

fn parse_rgb(color: &str) -> Option<(f32, f32, f32)> {
    let hex = color.strip_prefix('#')?;
    // `len()` is a byte count; require ASCII so the byte slices below always land
    // on char boundaries. A multibyte char (e.g. 'é') would pass the length check
    // and then panic on `&hex[0..2]`. `color` comes from untrusted document JSON.
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let red = u8::from_str_radix(&hex[0..2], 16).ok()? as f32 / 255.0;
    let green = u8::from_str_radix(&hex[2..4], 16).ok()? as f32 / 255.0;
    let blue = u8::from_str_radix(&hex[4..6], 16).ok()? as f32 / 255.0;
    Some((red, green, blue))
}

fn pdf_number(value: f32) -> String {
    if value.fract().abs() < 0.001 {
        format!("{value:.0}")
    } else {
        format!("{value:.3}")
    }
}

fn pdf_text_string(text: &str) -> String {
    let mut output = String::from("<FEFF");
    for unit in text.encode_utf16() {
        output.push_str(&format!("{unit:04X}"));
    }
    output.push('>');
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_an_empty_document() {
        let mut document = DocumentData::new("doc", "Empty", 612.0, 792.0);
        document.pages.clear();

        assert_eq!(
            export_document_to_pdf(&document, &PdfExportOptions::default(), &[]),
            Err(PdfExportError::EmptyDocument)
        );
    }

    #[test]
    fn template_draws_lines_only_for_known_ids() {
        let document = DocumentData::new("doc", "Grid", 720.0, 960.0);
        let page = &document.pages[0];

        let mut grid = String::new();
        append_template(&mut grid, page, "grid");
        assert!(
            grid.contains(" m ") && grid.contains(" l S") && grid.contains("RG"),
            "grid draws stroked lines: {grid}"
        );

        let mut lined = String::new();
        append_template(&mut lined, page, "lined");
        assert!(lined.contains(" l S"), "lined draws rules");

        // A PDF-backed doc (`pdf`) or a blank note draws no template.
        let mut blank = String::new();
        append_template(&mut blank, page, "pdf");
        assert!(blank.is_empty(), "unknown template draws nothing");
    }

    #[test]
    fn rejects_non_positive_page_dimensions() {
        let mut document = DocumentData::new("doc", "Invalid", 612.0, 792.0);
        document.pages[0].width = 0.0;

        assert_eq!(
            export_document_to_pdf(&document, &PdfExportOptions::default(), &[]),
            Err(PdfExportError::InvalidPageSize {
                page_id: "page_001".to_string(),
                width: 0.0,
                height: 792.0,
            })
        );
    }

    #[test]
    fn emitted_xref_offsets_are_valid_and_deterministic() {
        let document = DocumentData::new("doc", "Deterministic", 612.0, 792.0);
        let options = PdfExportOptions::default();
        let first = export_document_to_pdf(&document, &options, &[]).unwrap();
        let second = export_document_to_pdf(&document, &options, &[]).unwrap();
        assert_eq!(first, second);

        let startxref_marker = find(&first, b"startxref\n", 0);
        let eof = find(&first, b"\n%%EOF", startxref_marker);
        let xref_offset: usize =
            std::str::from_utf8(&first[startxref_marker + b"startxref\n".len()..eof])
                .unwrap()
                .trim()
                .parse()
                .unwrap();
        assert!(first[xref_offset..].starts_with(b"xref\n"));

        let trailer = find(&first, b"trailer\n", xref_offset);
        let mut lines = std::str::from_utf8(&first[xref_offset..trailer])
            .unwrap()
            .lines();
        assert_eq!(lines.next(), Some("xref"));
        let header: Vec<usize> = lines
            .next()
            .unwrap()
            .split_whitespace()
            .map(|value| value.parse().unwrap())
            .collect();
        assert_eq!(header[0], 0);
        assert_eq!(lines.next(), Some("0000000000 65535 f "));
        for object_id in 1..header[1] {
            let line = lines.next().unwrap();
            let offset: usize = line[..10].parse().unwrap();
            assert!(first[offset..].starts_with(format!("{object_id} 0 obj\n").as_bytes()));
        }
    }

    fn find(bytes: &[u8], needle: &[u8], from: usize) -> usize {
        bytes[from..]
            .windows(needle.len())
            .position(|window| window == needle)
            .map(|offset| from + offset)
            .expect("PDF marker must exist")
    }
}
