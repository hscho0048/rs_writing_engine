use std::collections::BTreeSet;
use std::fmt;

use crate::render::color::parse as parse_color;
use crate::render::ink_path::base_stroke_width;
use crate::render::render_item::RenderItem;
use crate::stroke::stroke_style::BlendMode;
use crate::search::handwriting_index::HandwritingIndexEntry;
use crate::storage::document_data::DocumentData;
use crate::storage::page_data::PageData;
use crate::stroke::stroke::Stroke;
use crate::tool::tool_type::ToolType;

use super::annotations::{
    add_annotation_objects, add_ocr_font, annotation_refs, append_annotation_overlay,
    append_invisible_text,
};
use super::page_template::{append_template, is_dark};
use super::pdf_builder::PdfBuilder;
use super::pdf_export_model::PdfExportOptions;
use super::pencil::{pencil_masks, PencilMask};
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

    let ocr_font_id = add_ocr_font(&mut builder);
    // The screen takes paper colour and ruling options from the first page for
    // every page (library_listing.rs), so the export does too.
    let paper = document
        .pages
        .first()
        .and_then(|page| page.template_options.as_ref());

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
        let mut states = BTreeSet::new();
        let mut masks: Vec<PencilMask> = Vec::new();
        let (content, ink) =
            build_page_content(page, options, &page_ocr_entries, paper, &mut states, &mut masks);
        let mut xobjects: Vec<(String, usize)> = masks
            .iter()
            .enumerate()
            .map(|(index, mask)| (format!("Pencil{index}"), builder.add_object(mask.object())))
            .collect();
        if let Some(ink) = ink {
            // Isolated, as the page's ink is on screen: the pencil multiplies with other
            // ink and not with the paper, a source page or a picture.
            let id = builder.add_stream_with(
                &format!(
                    "/Type /XObject /Subtype /Form /BBox [0 0 {} {}] \
                     /Group << /S /Transparency /I true /CS /DeviceRGB >> /Resources {} ",
                    pdf_number(page.width),
                    pdf_number(page.height),
                    page_resources(ocr_font_id, &states, &xobjects)
                ),
                ink.as_bytes(),
            );
            xobjects = vec![(INK_GROUP.to_string(), id)];
        }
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
                page_resources(ocr_font_id, &states, &xobjects),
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

/// The page's ink as one transparency group, on pages with pencil ink.
const INK_GROUP: &str = "InkGroup";

/// Where the host slots an image template (only written with the background on).
pub const TEMPLATE_MARKER: &str = "% inkdesk:template\n";

fn build_page_content(
    page: &PageData,
    options: &PdfExportOptions,
    ocr_entries: &[&HandwritingIndexEntry],
    paper: Option<&serde_json::Value>,
    states: &mut BTreeSet<InkState>,
    masks: &mut Vec<PencilMask>,
) -> (String, Option<String>) {
    let mut content = String::new();

    // Multiply on dark paper hides the ink; the screen drops it there too.
    let dark_paper = options.include_background && paper_colour(page, paper).is_some_and(is_dark);

    if options.include_background {
        append_background(&mut content, page, paper);
        // An image template goes here: over the paper, under the ruling.
        content.push_str(TEMPLATE_MARKER);
        if let Some(template) = &options.template {
            append_template(&mut content, page, template, paper);
        }
    }
    // The host splits the page content here to slot page images between the
    // background/template and the ink (pdf_overlay.rs); a `%` comment is inert
    // to every PDF reader.
    content.push_str(INK_MARKER);

    // Highlighter under the ink, as the screen draws it (editor-page-surface.jsx).
    let (highlights, ink): (Vec<_>, Vec<_>) = page
        .strokes
        .iter()
        .partition(|stroke| matches!(stroke.tool_type, ToolType::Highlighter));
    for stroke in highlights {
        append_stroke(&mut content, page, stroke, options, dark_paper, states, masks);
    }
    let grouped = options.include_writing
        && ink.iter().any(|stroke| matches!(stroke.tool_type, ToolType::Pencil));
    let mut group = String::new();
    for stroke in ink {
        let target = if grouped { &mut group } else { &mut content };
        append_stroke(target, page, stroke, options, dark_paper, states, masks);
    }
    if grouped {
        content.push_str(&format!("q\n/{INK_GROUP} Do\nQ\n"));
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

    (content, grouped.then_some(group))
}

/// The paper colour of a page: a colour stored on the page itself, else the
/// note's `backgroundColor` option. A source-PDF page brings its own paper.
pub(super) fn paper_colour(
    page: &PageData,
    paper: Option<&serde_json::Value>,
) -> Option<(f32, f32, f32)> {
    let background = page.background.as_deref().unwrap_or("");
    if background.starts_with("pdf://") {
        return None;
    }
    let option = || parse_color(paper?.get("backgroundColor")?.as_str()?);
    parse_color(background)
        .or_else(option)
        .map(|(red, green, blue, _)| (red, green, blue))
}

fn append_background(content: &mut String, page: &PageData, paper: Option<&serde_json::Value>) {
    let Some((red, green, blue)) = paper_colour(page, paper) else {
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
    dark_paper: bool,
    states: &mut BTreeSet<InkState>,
    masks: &mut Vec<PencilMask>,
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

    let (red, green, blue, colour_alpha) =
        parse_color(&stroke.style.color).unwrap_or((0.0, 0.0, 0.0, 1.0));
    let pencil = matches!(stroke.tool_type, ToolType::Pencil);
    let item = RenderItem::from_stroke(stroke, false);
    let grain = if pencil { pencil_masks(&item) } else { Vec::new() };
    // As on screen: colour alpha and stroke opacity multiply. The pencil's density is
    // in its grain; one too large for that is its silhouette in a flat tone.
    let opacity = if grain.is_empty() { stroke.effective_opacity() } else { 1.0 };
    let alpha = (colour_alpha * opacity).clamp(0.0, 1.0);
    let multiply =
        !dark_paper && (is_highlighter || matches!(stroke.style.blend_mode, BlendMode::Multiply));
    let state = ((alpha * 100.0).round() as u32, multiply);
    states.insert(state);
    let graphics_state = format!("/{}", state_name(state));

    // The same geometry the app draws: a filled pressure-width ribbon (plus its
    // round joins) or a smooth centreline, from the engine's ink builders.
    // Strokes without one (shapes) keep the constant-width polyline below.
    if !grain.is_empty() {
        for mask in grain {
            let (width, height) = mask.size();
            let (x, y) = page_point_to_pdf(mask.x, mask.y + height, page.height);
            content.push_str(&format!(
                "q\n{graphics_state} gs\n{} {} {} rg\n{} 0 0 {} {} {} cm\n/Pencil{} Do\nQ\n",
                pdf_number(red),
                pdf_number(green),
                pdf_number(blue),
                pdf_number(width),
                pdf_number(height),
                pdf_number(x),
                pdf_number(y),
                masks.len()
            ));
            masks.push(mask);
        }
        return;
    }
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
                let width = pdf_number(base_stroke_width(f64::from(stroke.style.width)) as f32);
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

/// (opacity in percent, multiply blend) of one `ExtGState`.
type InkState = (u32, bool);

/// The three states annotations use; every page defines them.
const FIXED_STATES: [InkState; 3] = [(100, false), (70, false), (45, true)];

fn state_name((percent, multiply): InkState) -> String {
    match (percent, multiply) {
        (100, false) => "GSNormal".to_string(),
        (70, false) => "GSTranslucent".to_string(),
        (45, true) => "GSHighlight".to_string(),
        (_, false) => format!("GSa{percent}"),
        (_, true) => format!("GSm{percent}"),
    }
}

fn page_resources(ocr_font_id: usize, used: &BTreeSet<InkState>, xobjects: &[(String, usize)]) -> String {
    let mut states = BTreeSet::from(FIXED_STATES);
    states.extend(used);
    let states: String = states
        .into_iter()
        .map(|state| {
            let alpha = pdf_number(state.0 as f32 / 100.0);
            let blend = if state.1 { " /BM /Multiply" } else { "" };
            format!(
                " /{} << /Type /ExtGState /CA {alpha} /ca {alpha}{blend} >>",
                state_name(state)
            )
        })
        .collect();
    let named: String = xobjects.iter().map(|(name, id)| format!(" /{name} {id} 0 R")).collect();
    let xobjects = if named.is_empty() { named } else { format!(" /XObject <<{named} >>") };
    format!("<< /Font << /F1 {ocr_font_id} 0 R >> /ExtGState <<{states} >>{xobjects} >>")
}

pub(super) fn page_point_to_pdf(x: f32, y: f32, page_height: f32) -> (f32, f32) {
    (x, page_height - y)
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
    fn pencil_exports_as_grain_masks_in_its_colour() {
        use crate::stroke::stroke_point::StrokePoint;
        use crate::stroke::stroke_style::StrokeStyle;

        let mut document = DocumentData::new("doc", "Pencil", 612.0, 792.0);
        let page = &mut document.pages[0];
        let points = (0..20).map(|i| StrokePoint::new(100.0 + 9.0 * i as f32, 100.0, i)).collect();
        let id = page.page_id.clone();
        let style = StrokeStyle::pen("#ff0000", 6.0);
        page.add_stroke(Stroke::new("s".into(), id, ToolType::Pencil, style, points, 0));
        let pdf = export_document_to_pdf(&document, &PdfExportOptions::default(), &[]).unwrap();
        let text = String::from_utf8_lossy(&pdf).into_owned();
        assert!(text.contains("1 0 0 rg"), "the stroke's own colour");
        assert!(text.contains("/Pencil0 Do") && text.contains("/XObject << /Pencil0 "), "drawn and named");
        assert!(text.contains("/ImageMask true"));
        // Multiplied inside the isolated group, which lies on the page as it is.
        assert!(text.contains("/InkGroup Do") && text.contains("/S /Transparency /I true"));
    }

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
        append_template(&mut grid, page, "grid", None);
        assert!(
            grid.contains(" m ") && grid.contains(" l S") && grid.contains("RG"),
            "grid draws stroked lines: {grid}"
        );

        let mut lined = String::new();
        append_template(&mut lined, page, "lined", None);
        assert!(lined.contains(" l S"), "lined draws rules");

        // A PDF-backed doc (`pdf`) or a blank note draws no template.
        let mut blank = String::new();
        append_template(&mut blank, page, "pdf", None);
        assert!(blank.is_empty(), "unknown template draws nothing");

        // Cornell and dot used to fall through to blank (exported as empty paper).
        for id in ["cornell", "dot"] {
            let mut drawn = String::new();
            append_template(&mut drawn, page, id, None);
            assert!(drawn.contains(" l S") && drawn != blank, "{id} draws its ruling");
        }

        let guided = serde_json::json!({ "centerLine": true });
        let mut center = String::new();
        append_template(&mut center, page, "blank", Some(&guided));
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
        append_stroke(
            &mut pen_content,
            page,
            &pen,
            &PdfExportOptions::default(),
            false,
            &mut BTreeSet::new(),
            &mut Vec::new(),
        );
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
            false,
            &mut BTreeSet::new(),
            &mut Vec::new(),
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
