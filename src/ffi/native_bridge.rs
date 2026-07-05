use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;

use crate::engine::workspace_engine::{PageViewRequest, WorkspaceEngine};
use crate::engine::writing_engine::WritingEngine;
use crate::input::input_event::InputEvent;
use crate::pdf::pdf_export_model::PdfExportOptions;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::SearchQuery;

#[repr(C)]
pub struct FfiBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub capacity: usize,
}

impl FfiBytes {
    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            capacity: 0,
        }
    }
}

pub fn create_native_engine(
    document_id: &str,
    title: &str,
    width: f32,
    height: f32,
) -> WritingEngine {
    WritingEngine::new(document_id, title, width, height)
}

/// Run `f`, converting any panic into a JSON error string so it never unwinds
/// across the C FFI boundary (which is undefined behavior / process abort).
fn guard_string(f: impl FnOnce() -> *mut c_char) -> *mut c_char {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| string_to_c(error_json("internal panic")))
}

/// Panic-safe variant returning empty bytes on panic.
fn guard_bytes(f: impl FnOnce() -> FfiBytes) -> FfiBytes {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| FfiBytes::empty())
}

/// Panic-safe variant returning a null pointer on panic.
fn guard_ptr<T>(f: impl FnOnce() -> *mut T) -> *mut T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(ptr::null_mut())
}

/// # Safety
///
/// `document_id` and `title` must be valid null-terminated UTF-8 C strings, or null to use defaults.
/// The returned pointer must be released with `writing_engine_free`.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_create(
    document_id: *const c_char,
    title: *const c_char,
    width: f32,
    height: f32,
) -> *mut WritingEngine {
    guard_ptr(|| {
        let document_id = unsafe { read_optional_c_string(document_id) }
            .unwrap_or_else(|| "document_001".to_string());
        let title =
            unsafe { read_optional_c_string(title) }.unwrap_or_else(|| "Untitled".to_string());
        Box::into_raw(Box::new(WritingEngine::new(
            document_id,
            title,
            width,
            height,
        )))
    })
}

/// # Safety
///
/// `json` must be a valid null-terminated UTF-8 C string containing serialized `DocumentData`.
/// The returned pointer must be released with `writing_engine_free`.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_load_document_json(
    json: *const c_char,
) -> *mut WritingEngine {
    guard_ptr(|| {
        let Some(json) = (unsafe { read_optional_c_string(json) }) else {
            return ptr::null_mut();
        };
        match WritingEngine::load_document_json(&json) {
            Ok(engine) => Box::into_raw(Box::new(engine)),
            Err(_) => ptr::null_mut(),
        }
    })
}

/// # Safety
///
/// `engine` must be a pointer returned by this library and must not be used after this call.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_free(engine: *mut WritingEngine) {
    if !engine.is_null() {
        drop(unsafe { Box::from_raw(engine) });
    }
}

/// # Safety
///
/// `engine` must be a valid engine pointer and `input_json` must be a valid null-terminated UTF-8 C string.
/// The returned string must be released with `writing_engine_free_string`.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_handle_pointer_event_json(
    engine: *mut WritingEngine,
    input_json: *const c_char,
) -> *mut c_char {
    guard_string(|| {
        let Some(engine) = (unsafe { engine.as_mut() }) else {
            return string_to_c(error_json("null engine"));
        };
        let Some(input_json) = (unsafe { read_optional_c_string(input_json) }) else {
            return string_to_c(error_json("null input_json"));
        };

        let response = serde_json::from_str::<InputEvent>(&input_json)
            .map_err(|error| error.to_string())
            .and_then(|event| {
                let packet = engine.handle_pointer_event(event);
                serde_json::to_string(&packet).map_err(|error| error.to_string())
            });
        result_string_to_c(response)
    })
}

/// # Safety
///
/// `engine` must be a valid engine pointer. The returned string must be released with
/// `writing_engine_free_string`.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_save_document_json(
    engine: *const WritingEngine,
) -> *mut c_char {
    guard_string(|| {
        let Some(engine) = (unsafe { engine.as_ref() }) else {
            return string_to_c(error_json("null engine"));
        };
        result_string_to_c(
            engine
                .save_document_json()
                .map_err(|error| error.to_string()),
        )
    })
}

/// # Safety
///
/// `engine` must be a valid engine pointer and `ocr_json` must be a valid null-terminated UTF-8 C string.
/// The returned string must be released with `writing_engine_free_string`.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_apply_ocr_result_json(
    engine: *mut WritingEngine,
    ocr_json: *const c_char,
) -> *mut c_char {
    guard_string(|| {
        let Some(engine) = (unsafe { engine.as_mut() }) else {
            return string_to_c(error_json("null engine"));
        };
        let Some(ocr_json) = (unsafe { read_optional_c_string(ocr_json) }) else {
            return string_to_c(error_json("null ocr_json"));
        };

        match serde_json::from_str::<OcrResult>(&ocr_json) {
            Ok(result) => {
                engine.apply_ocr_result(result);
                string_to_c(r#"{"ok":true}"#.to_string())
            }
            Err(error) => string_to_c(error_json(&error.to_string())),
        }
    })
}

/// # Safety
///
/// `engine` must be a valid engine pointer and `query_json` must be a valid null-terminated UTF-8 C string.
/// The returned string must be released with `writing_engine_free_string`.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_search_json(
    engine: *const WritingEngine,
    query_json: *const c_char,
) -> *mut c_char {
    guard_string(|| {
        let Some(engine) = (unsafe { engine.as_ref() }) else {
            return string_to_c(error_json("null engine"));
        };
        let Some(query_json) = (unsafe { read_optional_c_string(query_json) }) else {
            return string_to_c(error_json("null query_json"));
        };

        let response = serde_json::from_str::<SearchQuery>(&query_json)
            .map_err(|error| error.to_string())
            .and_then(|query| {
                serde_json::to_string(&engine.search_handwriting_with_query(query))
                    .map_err(|error| error.to_string())
            });
        result_string_to_c(response)
    })
}

/// # Safety
///
/// `engine` must be a valid engine pointer. `options_json` may be null or a valid null-terminated UTF-8
/// C string containing `PdfExportOptions`. The returned bytes must be released with
/// `writing_engine_free_bytes`.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_export_pdf_bytes(
    engine: *const WritingEngine,
    options_json: *const c_char,
) -> FfiBytes {
    guard_bytes(|| {
        let Some(engine) = (unsafe { engine.as_ref() }) else {
            return FfiBytes::empty();
        };
        let options = match unsafe { read_optional_c_string(options_json) } {
            Some(json) if !json.trim().is_empty() => {
                match serde_json::from_str::<PdfExportOptions>(&json) {
                    Ok(options) => options,
                    Err(_) => return FfiBytes::empty(),
                }
            }
            _ => PdfExportOptions::default(),
        };

        match engine.export_pdf(options) {
            Ok(bytes) => vec_to_ffi_bytes(bytes),
            Err(_) => FfiBytes::empty(),
        }
    })
}

/// # Safety
///
/// `value` must be a string pointer returned by this library and must not be used after this call.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_free_string(value: *mut c_char) {
    if !value.is_null() {
        drop(unsafe { CString::from_raw(value) });
    }
}

/// # Safety
///
/// `bytes` must be a byte buffer returned by this library and must not be used after this call.
#[no_mangle]
pub unsafe extern "C" fn writing_engine_free_bytes(bytes: FfiBytes) {
    if !bytes.ptr.is_null() {
        drop(unsafe { Vec::from_raw_parts(bytes.ptr, bytes.len, bytes.capacity) });
    }
}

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

unsafe fn read_optional_c_string(value: *const c_char) -> Option<String> {
    if value.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(value) }
        .to_str()
        .ok()
        .map(ToOwned::to_owned)
}

fn result_string_to_c(result: Result<String, String>) -> *mut c_char {
    match result {
        Ok(value) => string_to_c(value),
        Err(error) => string_to_c(error_json(&error)),
    }
}

fn string_to_c(value: String) -> *mut c_char {
    let sanitized = value.replace('\0', "\\u0000");
    CString::new(sanitized)
        .expect("sanitized string has no null bytes")
        .into_raw()
}

fn error_json(message: &str) -> String {
    let escaped = serde_json::to_string(message).expect("serializing a string cannot fail");
    format!("{{\"error\":{escaped}}}")
}

fn vec_to_ffi_bytes(mut bytes: Vec<u8>) -> FfiBytes {
    let result = FfiBytes {
        ptr: bytes.as_mut_ptr(),
        len: bytes.len(),
        capacity: bytes.capacity(),
    };
    std::mem::forget(bytes);
    result
}
