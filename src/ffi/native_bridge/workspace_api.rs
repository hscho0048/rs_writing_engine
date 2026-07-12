use std::os::raw::c_char;

use crate::engine::workspace_engine::{PageViewRequest, WorkspaceEngine};
use crate::input::input_event::InputEvent;
use crate::search::search_index::SearchQuery;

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
