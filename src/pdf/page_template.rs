//! Page template ruling (grid / lined / eng) drawn into a PDF page. Split out of
//! pdf_writer.rs.

use crate::storage::page_data::PageData;

use super::pdf_writer::pdf_number;

/// Draw the frontend page template (grid / lined / eng) as faint vector lines,
/// mirroring `paintAiCapturePageBackground` so a PDF export of a plain note keeps
/// its ruling instead of coming out with strokes on blank white. PDF space is
/// y-up (origin bottom-left), so top-anchored rules are flipped via `page.height`.
/// Unknown ids (including a PDF-backed doc's `pdf`) draw nothing.
pub(super) fn append_template(content: &mut String, page: &PageData, template: &str) {
    let (w, h) = (page.width, page.height);
    // Same knobs editor-page-template.jsx reads. Only the cornell / dot branches
    // and the centre guide honour them; grid / lined keep their historic fixed look.
    let options = page.template_options.as_ref();
    let option = |key: &str| {
        options
            .and_then(|options| options.get(key))
            .and_then(|value| value.as_f64())
            .map(|value| value as f32)
    };
    let spacing = option("lineSpacing").unwrap_or(1.0).clamp(0.5, 2.0);
    let sw = option("strokeWidth").filter(|v| *v > 0.0).unwrap_or(1.0);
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
        "cornell" => {
            // editor-page-template.jsx cornell: cue column at 28% width, summary
            // band from 83% height, rules every 28*spacing from 44 down to the band.
            let (cue_x, summary_top) = (w * 0.28, h * 0.83);
            let step = 28.0 * spacing;
            content.push_str(&format!("q\n0.85 0.87 0.9 RG\n{} w\n", pdf_number(0.9 * sw)));
            let mut top = 44.0 + step;
            while top < summary_top - 8.0 {
                let y = h - top;
                content.push_str(&format!(
                    "{} {} m {} {} l S\n",
                    pdf_number(cue_x),
                    pdf_number(y),
                    pdf_number(w),
                    pdf_number(y)
                ));
                top += step;
            }
            let summary_y = h - summary_top;
            content.push_str(&format!(
                "Q\nq\n0.62 0.72 0.92 RG\n{} w\n{} {} m {} {} l S\n0 {} m {} {} l S\nQ\n",
                pdf_number(1.1 * sw),
                pdf_number(cue_x),
                pdf_number(h),
                pdf_number(cue_x),
                pdf_number(summary_y),
                pdf_number(summary_y),
                pdf_number(w),
                pdf_number(summary_y)
            ));
        }
        "dot" => {
            // Dots on the grid lattice (20*spacing from the top-left corner), each a
            // zero-length round-capped segment, so diameter = line width.
            let step = 20.0 * spacing;
            content.push_str(&format!("q\n0.62 0.67 0.74 RG\n1 J\n{} w\n", pdf_number(1.8 * sw)));
            let mut top = 0.0_f32;
            while top <= h {
                let y = h - top;
                let mut x = 0.0_f32;
                while x <= w {
                    content.push_str(&format!(
                        "{} {} m {} {} l S\n",
                        pdf_number(x),
                        pdf_number(y),
                        pdf_number(x),
                        pdf_number(y)
                    ));
                    x += step;
                }
                top += step;
            }
            content.push_str("Q\n");
        }
        _ => {}
    }
    let center_line = options
        .and_then(|options| options.get("centerLine"))
        .and_then(|value| value.as_bool())
        == Some(true);
    if center_line {
        content.push_str(&format!(
            "q\n0.62 0.72 0.92 RG\n{} w\n{} 0 m {} {} l S\nQ\n",
            pdf_number(sw.max(1.0)),
            pdf_number(w / 2.0),
            pdf_number(w / 2.0),
            pdf_number(h)
        ));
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
