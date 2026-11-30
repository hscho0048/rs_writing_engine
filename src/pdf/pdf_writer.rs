use std::fmt;

use crate::render::render_item::RenderItem;
use crate::search::handwriting_index::HandwritingIndexEntry;
use crate::storage::document_data::DocumentData;
use crate::storage::page_data::PageData;
use crate::stroke::stroke::Stroke;
use crate::tool::tool_type::ToolType;

use super::annotations::{
    add_annotation_objects, annotation_refs, append_annotation_overlay, append_invisible_text,
};
use super::page_template::append_template;
use super::pdf_builder::PdfBuilder;
use super::pdf_export_model::PdfExportOptions;
use super::svg_path::append_svg_path;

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

    // The same geometry the app draws: a filled pressure-width ribbon (plus its
    // round joins) or a smooth centreline, from the engine's ink builders.
    // Strokes without one (shapes) keep the constant-width polyline below.
    let item = RenderItem::from_stroke(stroke, false);
    if let Some(d) = item.path_d.as_deref() {
        let mut path = String::new();
        let joins = if item.path_fill {
            item.path_joins.as_deref().unwrap_or("")
        } else {
            ""
        };
        if append_svg_path(&mut path, d, page.height)
            && append_svg_path(&mut path, joins, page.height)
        {
            let (red, green, blue) = (pdf_number(red), pdf_number(green), pdf_number(blue));
            content.push_str("q\n");
            if item.path_fill {
                content.push_str(&format!(
                    "{graphics_state} gs\n{red} {green} {blue} rg\n{path}f\nQ\n"
                ));
            } else {
                let width = pdf_number(stroke.style.width.max(0.75));
                content.push_str(&format!(
                    "{graphics_state} gs\n{red} {green} {blue} RG\n{width} w\n1 J\n1 j\n{path}S\nQ\n"
                ));
            }
            return;
        }
    }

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

fn page_resources() -> &'static str {
    "<< /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> /ExtGState << /GSNormal << /Type /ExtGState /CA 1 /ca 1 >> /GSTranslucent << /Type /ExtGState /CA 0.7 /ca 0.7 >> /GSHighlight << /Type /ExtGState /CA 0.45 /ca 0.45 /BM /Multiply >> >> >>"
}

pub(super) fn page_point_to_pdf(x: f32, y: f32, page_height: f32) -> (f32, f32) {
    (x, page_height - y)
}

pub(super) fn parse_rgb(color: &str) -> Option<(f32, f32, f32)> {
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

pub(super) fn pdf_number(value: f32) -> String {
    if value.fract().abs() < 0.001 {
        format!("{value:.0}")
    } else {
        format!("{value:.3}")
    }
}

pub(super) fn pdf_text_string(text: &str) -> String {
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

        // Cornell and dot used to fall through to blank (exported as empty paper).
        for id in ["cornell", "dot"] {
            let mut drawn = String::new();
            append_template(&mut drawn, page, id);
            assert!(drawn.contains(" l S") && drawn != blank, "{id} draws its ruling");
        }

        let mut guided = page.clone();
        guided.template_options = Some(serde_json::json!({ "centerLine": true }));
        let mut center = String::new();
        append_template(&mut center, &guided, "blank");
        assert!(center.contains("360 0 m 360 960 l S"), "centre guide: {center}");
    }

    #[test]
    fn ink_exports_as_the_vector_geometry_the_app_draws() {
        use crate::stroke::stroke_point::StrokePoint;
        use crate::stroke::stroke_style::StrokeStyle;

        let page = &DocumentData::new("doc", "Ink", 720.0, 960.0).pages[0];
        let points = |pressures: &[f32]| -> Vec<StrokePoint> {
            pressures
                .iter()
                .enumerate()
                .map(|(index, pressure)| {
                    let mut point = StrokePoint::new(
                        20.0 + index as f32 * 12.0,
                        40.0 + (index % 3) as f32 * 6.0,
                        index as u64,
                    );
                    point.pressure = *pressure;
                    point
                })
                .collect()
        };
        let mut style = StrokeStyle::pen("#111111", 4.0);
        style.pressure_enabled = true;
        let pen = Stroke::new(
            "s1".into(),
            page.page_id.clone(),
            ToolType::Pen,
            style,
            points(&[0.2, 0.5, 0.9, 1.0, 0.6, 0.3, 0.1]),
            0,
        );
        let mut pen_content = String::new();
        append_stroke(&mut pen_content, page, &pen, &PdfExportOptions::default());
        // A pressure stroke is a FILLED ribbon with curved join discs, not a
        // constant-width line.
        assert!(
            pen_content.contains(" rg\n") && pen_content.ends_with("f\nQ\n"),
            "{pen_content}"
        );
        assert!(
            pen_content.contains(" c\n"),
            "joins are curves: {pen_content}"
        );
        assert!(
            !pen_content.contains(" w\n"),
            "no fixed line width: {pen_content}"
        );

        let highlighter = Stroke::new(
            "s2".into(),
            page.page_id.clone(),
            ToolType::Highlighter,
            StrokeStyle::highlighter("#ffee00", 14.0),
            points(&[1.0, 1.0, 1.0, 1.0, 1.0]),
            0,
        );
        let mut highlight_content = String::new();
        append_stroke(
            &mut highlight_content,
            page,
            &highlighter,
            &PdfExportOptions::default(),
        );
        // Constant width stays a stroked centreline, now smoothed with curves.
        assert!(
            highlight_content.contains("14 w\n") && highlight_content.ends_with("S\nQ\n"),
            "{highlight_content}"
        );
        assert!(highlight_content.contains(" c\n"), "{highlight_content}");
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
