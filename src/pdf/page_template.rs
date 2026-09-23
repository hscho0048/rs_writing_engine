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
