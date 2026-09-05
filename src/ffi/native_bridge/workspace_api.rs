use std::os::raw::c_char;

use crate::engine::workspace_engine::{PageViewRequest, WorkspaceEngine};
use crate::input::input_event::InputEvent;
use crate::search::search_index::SearchQuery;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;

use super::support::{
    error_json, guard_string, read_optional_c_string, result_string_to_c, string_to_c,
};

#[no_mangle]
pub extern "C" fn writing_workspace_create() -> *mut WorkspaceEngine {
    Box::into_raw(Box::new(WorkspaceEngine::new()))
}

/// # Safety
///
/// `workspace` must be a pointer returned by this library and must not be used after this call.
#[no_mangle]
pub unsafe extern "C" fn writing_workspace_free(workspace: *mut WorkspaceEngine) {
    if !workspace.is_null() {
        drop(unsafe { Box::from_raw(workspace) });
    }
}

/// # Safety
///
/// `workspace` must be valid and string pointers must be valid null-terminated UTF-8 C strings.
#[no_mangle]
pub unsafe extern "C" fn writing_workspace_open_new_document(
    workspace: *mut WorkspaceEngine,
    document_id: *const c_char,
    title: *const c_char,
    width: f32,
    height: f32,
) -> *mut c_char {
    guard_string(|| {
        let Some(workspace) = (unsafe { workspace.as_mut() }) else {
            return string_to_c(error_json("null workspace"));
        };
        let Some(document_id) = (unsafe { read_optional_c_string(document_id) }) else {
            return string_to_c(error_json("null document_id"));
        };
        let title =
            unsafe { read_optional_c_string(title) }.unwrap_or_else(|| "Untitled".to_string());
        match workspace.open_new_document(document_id, title, width, height) {
            Ok(()) => string_to_c(r#"{"ok":true}"#.to_string()),
            Err(error) => string_to_c(error_json(&error.to_string())),
        }
    })
}

/// # Safety
///
/// `workspace` must be valid and `input_json` must be a valid null-terminated UTF-8 C string.
#[no_mangle]
pub unsafe extern "C" fn writing_workspace_handle_pointer_event_json(
    workspace: *mut WorkspaceEngine,
    input_json: *const c_char,
) -> *mut c_char {
    guard_string(|| {
        let Some(workspace) = (unsafe { workspace.as_mut() }) else {
            return string_to_c(error_json("null workspace"));
        };
        let Some(input_json) = (unsafe { read_optional_c_string(input_json) }) else {
            return string_to_c(error_json("null input_json"));
        };
        let response = serde_json::from_str::<InputEvent>(&input_json)
            .map_err(|error| error.to_string())
            .and_then(|event| {
                workspace
                    .handle_pointer_event(event)
                    .map_err(|error| error.to_string())
            })
            .and_then(|packet| serde_json::to_string(&packet).map_err(|error| error.to_string()));
        result_string_to_c(response)
    })
}

/// # Safety
///
/// `workspace` must be valid and `requests_json` must be a valid null-terminated UTF-8 C string.
#[no_mangle]
pub unsafe extern "C" fn writing_workspace_render_pages_json(
    workspace: *mut WorkspaceEngine,
    requests_json: *const c_char,
) -> *mut c_char {
    guard_string(|| {
        let Some(workspace) = (unsafe { workspace.as_mut() }) else {
            return string_to_c(error_json("null workspace"));
        };
        let Some(requests_json) = (unsafe { read_optional_c_string(requests_json) }) else {
            return string_to_c(error_json("null requests_json"));
        };
        let response = serde_json::from_str::<Vec<PageViewRequest>>(&requests_json)
            .map_err(|error| error.to_string())
            .and_then(|requests| {
                workspace
                    .render_pages(&requests)
                    .map_err(|error| error.to_string())
            })
            .and_then(|results| serde_json::to_string(&results).map_err(|error| error.to_string()));
        result_string_to_c(response)
    })
}

/// # Safety
///
/// `workspace` must be valid and `query_json` must be a valid null-terminated UTF-8 C string.
#[no_mangle]
pub unsafe extern "C" fn writing_workspace_search_all_json(
    workspace: *const WorkspaceEngine,
    query_json: *const c_char,
) -> *mut c_char {
    guard_string(|| {
        let Some(workspace) = (unsafe { workspace.as_ref() }) else {
            return string_to_c(error_json("null workspace"));
        };
        let Some(query_json) = (unsafe { read_optional_c_string(query_json) }) else {
            return string_to_c(error_json("null query_json"));
        };
        let response = serde_json::from_str::<SearchQuery>(&query_json)
            .map_err(|error| error.to_string())
            .and_then(|query| {
                serde_json::to_string(&workspace.search_all_documents(query))
                    .map_err(|error| error.to_string())
            });
        result_string_to_c(response)
    })
}

/// The body of `writing_workspace_set_tool_style_json`.
///
/// A whole `StrokeStyle`, not the Tauri command's colour/width plus a fistful of
/// optional overrides: those overrides exist because Tauri commands take named
/// arguments and InkDesk's toolbar wants to nudge one field, and the per-tool
/// presets they start from (`style_for_tool`) are that shell's UI policy, not
/// the engine's. A C caller sends the style it wants.
#[derive(serde::Deserialize)]
struct ToolStyleRequest {
    tool: ToolType,
    style: StrokeStyle,
    /// Optional, because it is a per-device host preference on a different
    /// schedule from the toolbar — absent means "leave it alone", not "zero it".
    #[serde(default)]
    palm_rejection_ms: Option<u32>,
}

/// Push the active tool and its style, the one thing this ABI had no way to say.
///
/// `InputEvent::tool_type` has been informational since v2-3 (CONTRACT.md,
/// "Active tool"), so before this a host confined to `writing_engine.h` drew
/// with the pen defaults for the life of the process and could not change tools.
///
/// `json` is `{"tool": ToolType, "style": StrokeStyle, "palm_rejection_ms"?: u32}`.
/// Answers `{"ok":true}` or `{"error": "…"}`.
///
/// Mirrors the shell's `writing_engine_set_tool_style` Tauri command: `set_tool`
/// then `set_style`, in that order and against the same borrow, because
/// `set_tool` RESETS the style to that tool's defaults — the other order would
/// throw away everything the caller just sent. Nothing here special-cases a push
/// that lands mid-stroke: the engine's latch already gives the stroke in flight
/// the style it started with, and this one to the next stroke.
///
/// Workspace-only on purpose. `writing_engine_render_page_rgba` takes the same
/// `WorkspaceEngine*`, so a canvas that opens a document with
/// `writing_workspace_open_new_document` can set a tool, draw, render and check
/// itself without leaving this handle. The single-engine `writing_engine_*`
/// surface is the one that should shrink, not grow.
///
/// # Safety
///
/// `workspace` must be valid and `document_id` / `json` must be valid
/// null-terminated UTF-8 C strings. The returned string must be released with
/// `writing_engine_free_string`.
#[no_mangle]
pub unsafe extern "C" fn writing_workspace_set_tool_style_json(
    workspace: *mut WorkspaceEngine,
    document_id: *const c_char,
    json: *const c_char,
) -> *mut c_char {
    guard_string(|| {
        let Some(workspace) = (unsafe { workspace.as_mut() }) else {
            return string_to_c(error_json("null workspace"));
        };
        let Some(document_id) = (unsafe { read_optional_c_string(document_id) }) else {
            return string_to_c(error_json("null document_id"));
        };
        let Some(json) = (unsafe { read_optional_c_string(json) }) else {
            return string_to_c(error_json("null json"));
        };
        let request = match serde_json::from_str::<ToolStyleRequest>(&json) {
            Ok(request) => request,
            Err(error) => return string_to_c(error_json(&error.to_string())),
        };
        let Some(engine) = workspace.engine_mut(&document_id) else {
            return string_to_c(error_json(&format!("document not found: {document_id}")));
        };
        engine.set_tool(request.tool);
        engine.set_style(request.style);
        if let Some(milliseconds) = request.palm_rejection_ms {
            engine.set_palm_rejection_ms(milliseconds);
        }
        string_to_c(r#"{"ok":true}"#.to_string())
    })
}
