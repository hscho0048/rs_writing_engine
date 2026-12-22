//! The reference renderer over the C ABI (feature `reference-renderer`).
//!
//! Rasterizes one page of a workspace document to RGBA8 so an embedder can
//! compare its own drawing against the engine's definition without a Rust
//! toolchain — the same check `tests/reference_png.rs` runs in-tree.
//!
//! This is a verification entry point, not a display path. A host draws ink from
//! `RenderItem`; it does not ask the engine for pixels every frame.

use std::os::raw::c_char;
use std::ptr;

use crate::engine::workspace_engine::WorkspaceEngine;
use crate::render::reference::{output_fits, render_page};

use super::support::{guard_ptr, read_optional_c_string};

/// Render `page_id` of `document_id` at `scale` and return an RGBA8 buffer.
///
/// The buffer is row-major, `out_w * out_h * 4` bytes, **unpremultiplied**, with
/// a transparent background. `out_w` and `out_h` receive the pixel size —
/// `ceil(page_width * scale)` by `ceil(page_height * scale)` — and are the only
/// way to know the buffer's length, so a caller that passes null for either gets
/// null back rather than a buffer it cannot measure.
///
/// Returns null if the workspace, document or page is missing, if `scale` is not
/// a positive finite number, or on any internal panic.
///
/// # Safety
///
/// `workspace` must be a valid workspace pointer, `document_id` and `page_id`
/// valid null-terminated UTF-8 C strings, and `out_w` / `out_h` valid writable
/// `u32`s. Release the returned buffer with `writing_engine_free_bytes`, passing
/// `FfiBytes { ptr, len, capacity }` with **both** `len` and `capacity` set to
/// `*out_w * *out_h * 4`; the allocation is shrunk to exactly that size before
/// it is handed over, so the two are equal and the free is well-formed.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_render_page_rgba(
    workspace: *mut WorkspaceEngine,
    document_id: *const c_char,
    page_id: *const c_char,
    scale: f32,
    out_w: *mut u32,
    out_h: *mut u32,
) -> *mut u8 {
    guard_ptr(|| {
        if out_w.is_null() || out_h.is_null() || !scale.is_finite() || scale <= 0.0 {
            return ptr::null_mut();
        }
        let Some(workspace) = (unsafe { workspace.as_mut() }) else {
            return ptr::null_mut();
        };
        let (Some(document_id), Some(page_id)) = (
            unsafe { read_optional_c_string(document_id) },
            unsafe { read_optional_c_string(page_id) },
        ) else {
            return ptr::null_mut();
        };

        // The page's own size, not the caller's: the engine owns page bounds
        // (CONTRACT.md), and a render at some other size would not be the page.
        let Some((page_width, page_height)) = workspace
            .engine(&document_id)
            .and_then(|engine| engine.document().get_page(&page_id))
            .map(|page| (page.width, page.height))
        else {
            return ptr::null_mut();
        };
        let Ok(packet) = workspace.render_page(&document_id, &page_id) else {
            return ptr::null_mut();
        };

        if !output_fits(page_width, page_height, scale) {
            return ptr::null_mut();
        }
        let pixmap = render_page(&packet.render_items, page_width, page_height, scale);
        unsafe {
            *out_w = pixmap.width();
            *out_h = pixmap.height();
        }
        // `Pixmap` stores premultiplied RGBA; the ABI promises unpremultiplied,
        // which is what a caller blending into its own surface expects.
        let mut bytes: Vec<u8> = pixmap
            .pixels()
            .iter()
            .flat_map(|pixel| {
                let color = pixel.demultiply();
                [color.red(), color.green(), color.blue(), color.alpha()]
            })
            .collect();
        // Capacity == length, so the documented free is exact.
        bytes.shrink_to_fit();
        debug_assert_eq!(bytes.capacity(), bytes.len());
        let pointer = bytes.as_mut_ptr();
        std::mem::forget(bytes);
        pointer
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;
    use std::ptr;

    use super::*;
    use crate::ffi::native_bridge::{writing_engine_free_bytes, FfiBytes};
    use crate::stroke::stroke::Stroke;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::stroke::stroke_style::StrokeStyle;
    use crate::tool::tool_type::ToolType;

    fn workspace_with_one_stroke() -> Box<WorkspaceEngine> {
        let mut workspace = Box::new(WorkspaceEngine::new());
        workspace
            .open_new_document("doc_1", "Reference", 200.0, 100.0)
            .expect("a fresh document opens");
        let engine = workspace.engine_mut("doc_1").expect("the document is open");
        let page_id = engine.document().pages[0].page_id.clone();
        let mut stroke = Stroke::new(
            "stroke_1".to_string(),
            page_id,
            ToolType::Pen,
            StrokeStyle::pen("#1D3F8F", 6.0),
            (0..8)
                .map(|step| {
                    let mut point =
                        StrokePoint::new(20.0 + step as f32 * 20.0, 50.0, step as u64 + 1);
                    point.pressure = 0.2 + step as f32 * 0.1;
                    point
                })
                .collect(),
            1,
        );
        stroke.refresh_metrics();
        engine.document_mut().pages[0].strokes.push(stroke);
        workspace
    }

    /// Free the way the doc comment tells an embedder to, so the instructions
    /// are executed rather than merely written down.
    unsafe fn free_as_documented(pointer: *mut u8, width: u32, height: u32) {
        let len = width as usize * height as usize * 4;
        unsafe {
            writing_engine_free_bytes(FfiBytes {
                ptr: pointer,
                len,
                capacity: len,
            })
        };
    }

    #[test]
    fn the_c_abi_renders_a_page_of_committed_ink() {
        let mut workspace = workspace_with_one_stroke();
        let page_id = CString::new(workspace.engine("doc_1").unwrap().document().pages[0]
            .page_id
            .clone())
        .unwrap();
        let document_id = CString::new("doc_1").unwrap();
        let (mut width, mut height) = (0_u32, 0_u32);

        let pixels = unsafe {
            writing_engine_render_page_rgba(
                workspace.as_mut(),
                document_id.as_ptr(),
                page_id.as_ptr(),
                2.0,
                &mut width,
                &mut height,
            )
        };
        assert!(!pixels.is_null());
        // The page's own size at the requested scale, not the caller's guess.
        assert_eq!((width, height), (400, 200));

        let bytes = unsafe { std::slice::from_raw_parts(pixels, width as usize * height as usize * 4) };
        let inked = bytes.chunks_exact(4).filter(|pixel| pixel[3] > 0).count();
        assert!(inked > 500, "only {inked} inked pixels");
        // Unpremultiplied: the fully covered core keeps the ink's own channels
        // rather than channels scaled by their own alpha.
        assert!(
            bytes
                .chunks_exact(4)
                .any(|pixel| pixel[3] == 255 && pixel[2] > pixel[0]),
            "no opaque blue-dominant pixel — the buffer may be premultiplied"
        );

        unsafe { free_as_documented(pixels, width, height) };
    }

    #[test]
    fn a_missing_target_or_an_unusable_scale_returns_null_without_writing_a_size() {
        let mut workspace = workspace_with_one_stroke();
        let document_id = CString::new("doc_1").unwrap();
        let missing = CString::new("nope").unwrap();
        let page_id =
            CString::new(workspace.engine("doc_1").unwrap().document().pages[0].page_id.clone())
                .unwrap();
        let (mut width, mut height) = (0_u32, 0_u32);
        let mut render = |document: &CString, page: &CString, scale: f32| unsafe {
            writing_engine_render_page_rgba(
                workspace.as_mut(),
                document.as_ptr(),
                page.as_ptr(),
                scale,
                &mut width,
                &mut height,
            )
        };

        assert!(render(&missing, &page_id, 2.0).is_null(), "unknown document");
        assert!(render(&document_id, &missing, 2.0).is_null(), "unknown page");
        assert!(render(&document_id, &page_id, 0.0).is_null(), "zero scale");
        assert!(render(&document_id, &page_id, f32::NAN).is_null(), "NaN scale");
        assert_eq!((width, height), (0, 0), "a failed render wrote a size");

        // A null out-parameter would leave the caller unable to measure the
        // buffer it was handed, so it gets nothing instead.
        assert!(unsafe {
            writing_engine_render_page_rgba(
                workspace.as_mut(),
                document_id.as_ptr(),
                page_id.as_ptr(),
                2.0,
                ptr::null_mut(),
                &mut height,
            )
        }
        .is_null());
    }
}
