//! The Android embedding path (feature `android-jni`), a mirror of the C ABI's
//! workspace surface.
//!
//! Same calls, same JSON in and out, same `{"error": …}` on failure. A Kotlin
//! host and a native host therefore read the same half of CONTRACT.md, and a bug
//! found through one is a bug in the other — which is the only reason to have a
//! third bridge rather than let the Android host dlopen the C ABI itself.
//!
//! The workspace is a `jlong` handle: `create` leaks a `Box` and hands back its
//! address, `destroy` takes it back. That is the same contract
//! `writing_workspace_create` / `_free` have, with the same rule — one `destroy`
//! per `create`, and no call on a handle after it.
//!
//! Deliberately NOT here, for the reasons the C ABI already gives: the
//! single-document `writing_engine_*` half, PDF export, OCR and search.
//! `renderPageRgba` IS here, but only when `reference-renderer` is also on, so
//! an instrumented test can check the canvas against the engine on the device
//! rather than shipping pixels back to the host to be compared.

use jni::objects::{JClass, JString};
use jni::sys::{jfloat, jlong};
#[cfg(feature = "reference-renderer")]
use jni::sys::jbyteArray;
use jni::JNIEnv;

use crate::engine::workspace_engine::{PageViewRequest, WorkspaceEngine};
use crate::input::input_event::InputEvent;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;

/// The same `{"tool", "style"?, "palm_rejection_ms"?}` body the C ABI takes.
#[derive(serde::Deserialize)]
struct ToolStyleRequest {
    tool: ToolType,
    #[serde(default)]
    style: Option<StrokeStyle>,
    #[serde(default)]
    palm_rejection_ms: Option<u32>,
}

fn error(message: impl std::fmt::Display) -> String {
    serde_json::json!({ "error": message.to_string() }).to_string()
}

/// Every entry point answers with a Java string, so a failure to build one is
/// the only thing that can go wrong after the work is done: hand back null and
/// let the Kotlin side see it, rather than panicking across the boundary.
fn answer<'local>(env: &JNIEnv<'local>, value: String) -> JString<'local> {
    env.new_string(value)
        .unwrap_or_else(|_| unsafe { JString::from_raw(std::ptr::null_mut()) })
}

fn read(env: &mut JNIEnv, value: &JString) -> Option<String> {
    env.get_string(value).ok().map(|text| text.into())
}

/// A handle is only ever one this module created, so the reference is sound as
/// long as the Kotlin side keeps its half of the bargain: one `destroy` per
/// `create`, nothing afterwards.
unsafe fn workspace<'a>(handle: jlong) -> Option<&'a mut WorkspaceEngine> {
    if handle == 0 {
        return None;
    }
    Some(unsafe { &mut *(handle as *mut WorkspaceEngine) })
}

/// `writing_workspace_create`, as an address Kotlin holds in a `Long`.
#[no_mangle]
pub extern "system" fn Java_com_inkdesk_engine_WritingEngine_create(
    _env: JNIEnv,
    _class: JClass,
) -> jlong {
    Box::into_raw(Box::new(WorkspaceEngine::new())) as jlong
}

/// `writing_workspace_free`.
///
/// # Safety
///
/// `handle` must come from `create` and must not be used afterwards.
#[no_mangle]
pub unsafe extern "system" fn Java_com_inkdesk_engine_WritingEngine_destroy(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if handle != 0 {
        drop(unsafe { Box::from_raw(handle as *mut WorkspaceEngine) });
    }
}

/// `writing_workspace_open_new_document`.
///
/// # Safety
///
/// `handle` must be a live handle from `create`.
#[no_mangle]
pub unsafe extern "system" fn Java_com_inkdesk_engine_WritingEngine_openNewDocument<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass,
    handle: jlong,
    document_id: JString,
    title: JString,
    width: jfloat,
    height: jfloat,
) -> JString<'local> {
    let (Some(workspace), Some(document_id)) =
        (unsafe { workspace(handle) }, read(&mut env, &document_id))
    else {
        return answer(&env, error("null workspace or document_id"));
    };
    let title = read(&mut env, &title).unwrap_or_else(|| "Untitled".to_string());
    let value = match workspace.open_new_document(document_id, title, width, height) {
        Ok(()) => r#"{"ok":true}"#.to_string(),
        Err(problem) => error(problem),
    };
    answer(&env, value)
}

/// `writing_workspace_set_tool_style_json`. `style` is optional and absent means
/// that tool's engine defaults — see CONTRACT.md, "Active tool".
///
/// # Safety
///
/// `handle` must be a live handle from `create`.
#[no_mangle]
pub unsafe extern "system" fn Java_com_inkdesk_engine_WritingEngine_setToolStyleJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass,
    handle: jlong,
    document_id: JString,
    json: JString,
) -> JString<'local> {
    let (Some(workspace), Some(document_id), Some(json)) = (
        unsafe { workspace(handle) },
        read(&mut env, &document_id),
        read(&mut env, &json),
    ) else {
        return answer(&env, error("null workspace, document_id or json"));
    };
    let request = match serde_json::from_str::<ToolStyleRequest>(&json) {
        Ok(request) => request,
        Err(problem) => return answer(&env, error(problem)),
    };
    let Some(engine) = workspace.engine_mut(&document_id) else {
        return answer(&env, error(format_args!("document not found: {document_id}")));
    };
    engine.set_tool(request.tool);
    if let Some(style) = request.style {
        engine.set_style(style);
    }
    if let Some(milliseconds) = request.palm_rejection_ms {
        engine.set_palm_rejection_ms(milliseconds);
    }
    answer(&env, r#"{"ok":true}"#.to_string())
}

/// `writing_workspace_handle_pointer_event_json`.
///
/// # Safety
///
/// `handle` must be a live handle from `create`.
#[no_mangle]
pub unsafe extern "system" fn Java_com_inkdesk_engine_WritingEngine_handlePointerEventJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass,
    handle: jlong,
    input_json: JString,
) -> JString<'local> {
    let (Some(workspace), Some(input_json)) =
        (unsafe { workspace(handle) }, read(&mut env, &input_json))
    else {
        return answer(&env, error("null workspace or input_json"));
    };
    let value = serde_json::from_str::<InputEvent>(&input_json)
        .map_err(|problem| problem.to_string())
        .and_then(|event| {
            workspace
                .handle_pointer_event(event)
                .map_err(|problem| problem.to_string())
        })
        .and_then(|packet| serde_json::to_string(&packet).map_err(|problem| problem.to_string()))
        .unwrap_or_else(error);
    answer(&env, value)
}

/// `writing_workspace_render_pages_json`.
///
/// # Safety
///
/// `handle` must be a live handle from `create`.
#[no_mangle]
pub unsafe extern "system" fn Java_com_inkdesk_engine_WritingEngine_renderPagesJson<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass,
    handle: jlong,
    requests_json: JString,
) -> JString<'local> {
    let (Some(workspace), Some(requests_json)) =
        (unsafe { workspace(handle) }, read(&mut env, &requests_json))
    else {
        return answer(&env, error("null workspace or requests_json"));
    };
    let value = serde_json::from_str::<Vec<PageViewRequest>>(&requests_json)
        .map_err(|problem| problem.to_string())
        .and_then(|requests| {
            workspace
                .render_pages(&requests)
                .map_err(|problem| problem.to_string())
        })
        .and_then(|results| serde_json::to_string(&results).map_err(|problem| problem.to_string()))
        .unwrap_or_else(error);
    answer(&env, value)
}

/// `writing_engine_render_page_rgba`, as a `byte[]` of unpremultiplied row-major
/// RGBA8. Null if the document or page is missing or `scale` is unusable — the
/// size is `ceil(page_width * scale) * ceil(page_height * scale) * 4`, which the
/// caller can recompute, so nothing needs an out-parameter here.
///
/// Present only with `reference-renderer`, so an instrumented test can check the
/// canvas against the engine without leaving the device.
///
/// # Safety
///
/// `handle` must be a live handle from `create`.
#[cfg(feature = "reference-renderer")]
#[no_mangle]
pub unsafe extern "system" fn Java_com_inkdesk_engine_WritingEngine_renderPageRgba(
    mut env: JNIEnv,
    _class: JClass,
    handle: jlong,
    document_id: JString,
    page_id: JString,
    scale: jfloat,
) -> jbyteArray {
    use crate::render::reference::render_page;

    let null = std::ptr::null_mut();
    let (Some(workspace), Some(document_id), Some(page_id)) = (
        unsafe { workspace(handle) },
        read(&mut env, &document_id),
        read(&mut env, &page_id),
    ) else {
        return null;
    };
    if !scale.is_finite() || scale <= 0.0 {
        return null;
    }
    // The page's own size, not the caller's: the engine owns page bounds.
    let Some((page_width, page_height)) = workspace
        .engine(&document_id)
        .and_then(|engine| engine.document().get_page(&page_id))
        .map(|page| (page.width, page.height))
    else {
        return null;
    };
    let Ok(packet) = workspace.render_page(&document_id, &page_id) else {
        return null;
    };
    let pixmap = render_page(&packet.render_items, page_width, page_height, scale);
    // `Pixmap` stores premultiplied RGBA; the surface promises unpremultiplied,
    // which is what a caller blending into its own bitmap expects.
    let bytes: Vec<i8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .map(|channel| channel as i8)
        .collect();
    match env.byte_array_from_slice(unsafe {
        std::slice::from_raw_parts(bytes.as_ptr() as *const u8, bytes.len())
    }) {
        Ok(array) => array.into_raw(),
        Err(_) => null,
    }
}
