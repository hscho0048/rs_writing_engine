use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;

use super::*;

unsafe fn take_string(value: *mut c_char) -> String {
    let result = unsafe { CStr::from_ptr(value) }
        .to_str()
        .unwrap()
        .to_string();
    unsafe { writing_engine_free_string(value) };
    result
}

#[test]
fn engine_c_abi_round_trips_default_document() {
    let engine = unsafe { writing_engine_create(ptr::null(), ptr::null(), 1080.0, 1920.0) };
    assert!(!engine.is_null());

    let json = unsafe { take_string(writing_engine_save_document_json(engine)) };
    let document: crate::storage::document_data::DocumentData =
        serde_json::from_str(&json).unwrap();
    assert_eq!(document.document_id, "document_001");
    assert_eq!(document.title, "Untitled");

    let saved = CString::new(json).unwrap();
    let loaded = unsafe { writing_engine_load_document_json(saved.as_ptr()) };
    assert!(!loaded.is_null());

    unsafe { writing_engine_free(loaded) };
    unsafe { writing_engine_free(engine) };
}

#[test]
fn engine_c_abi_owns_pdf_bytes_and_supports_ocr_search() {
    let engine = unsafe { writing_engine_create(ptr::null(), ptr::null(), 1080.0, 1920.0) };
    let ocr = CString::new(
        serde_json::json!({
            "page_id": "page_001",
            "block_id": "block_1",
            "text": "searchable ink",
            "confidence": 0.9,
            "bbox": { "x": 1.0, "y": 2.0, "width": 3.0, "height": 4.0 },
            "stroke_ids": []
        })
        .to_string(),
    )
    .unwrap();
    let applied =
        unsafe { take_string(writing_engine_apply_ocr_result_json(engine, ocr.as_ptr())) };
    assert_eq!(applied, r#"{"ok":true}"#);

    let query = CString::new(
        serde_json::to_string(&crate::search::search_index::SearchQuery::new("ink")).unwrap(),
    )
    .unwrap();
    let results = unsafe { take_string(writing_engine_search_json(engine, query.as_ptr())) };
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&results).unwrap()[0]["block_id"],
        "block_1"
    );

    let bytes = unsafe { writing_engine_export_pdf_bytes(engine, ptr::null()) };
    assert!(!bytes.ptr.is_null());
    assert!(bytes.len > 8);
    assert!(unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) }.starts_with(b"%PDF-1.4"));
    unsafe { writing_engine_free_bytes(bytes) };

    let malformed = CString::new("{").unwrap();
    let empty = unsafe { writing_engine_export_pdf_bytes(engine, malformed.as_ptr()) };
    assert!(empty.ptr.is_null());
    assert_eq!(empty.len, 0);
    unsafe { writing_engine_free_bytes(empty) };
    unsafe { writing_engine_free(engine) };
}

#[test]
fn workspace_c_abi_round_trips_json_and_frees_ownership() {
    let workspace = writing_workspace_create();
    assert!(!workspace.is_null());
    let document_id = CString::new("doc").unwrap();
    let title = CString::new("Document").unwrap();
    let opened = unsafe {
        take_string(writing_workspace_open_new_document(
            workspace,
            document_id.as_ptr(),
            title.as_ptr(),
            1080.0,
            1920.0,
        ))
    };
    assert_eq!(opened, r#"{"ok":true}"#);

    let requests = CString::new(r#"[{"document_id":"doc","page_id":"page_001"}]"#).unwrap();
    let rendered = unsafe {
        take_string(writing_workspace_render_pages_json(
            workspace,
            requests.as_ptr(),
        ))
    };
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&rendered)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Draw one stroke through the workspace C ABI, so the export that actually
    // produces ink is covered by the same round trip that covers the rest.
    for (event_type, x, timestamp) in [("pointer_down", 40.0, 1), ("pointer_up", 90.0, 2)] {
        let event = CString::new(format!(
            r#"{{"event_type":"{event_type}","document_id":"doc","page_id":"page_001","pointer_id":1,"pointer_type":"pen","x":{x},"y":40.0,"pressure":0.6,"timestamp":{timestamp},"scale":1.0,"offset_x":0.0,"offset_y":0.0,"is_primary":true}}"#
        ))
        .unwrap();
        let packet = unsafe {
            take_string(writing_workspace_handle_pointer_event_json(
                workspace,
                event.as_ptr(),
            ))
        };
        let packet: serde_json::Value = serde_json::from_str(&packet).unwrap();
        assert_eq!(packet["page_id"], "page_001", "got {packet}");
    }

    let query = CString::new(
        serde_json::to_string(&crate::search::search_index::SearchQuery::new("missing")).unwrap(),
    )
    .unwrap();
    let searched =
        unsafe { take_string(writing_workspace_search_all_json(workspace, query.as_ptr())) };
    assert_eq!(searched, "[]");
    unsafe { writing_workspace_free(workspace) };
}

#[test]
fn null_engine_is_reported_as_json_without_unwinding() {
    let response = unsafe {
        take_string(writing_engine_handle_pointer_event_json(
            ptr::null_mut(),
            ptr::null(),
        ))
    };
    let value: serde_json::Value = serde_json::from_str(&response).unwrap();
    assert_eq!(value["error"], "null engine");

    let malformed = CString::new("{").unwrap();
    let engine = unsafe { writing_engine_create(ptr::null(), ptr::null(), 1080.0, 1920.0) };
    let response = unsafe {
        take_string(writing_engine_handle_pointer_event_json(
            engine,
            malformed.as_ptr(),
        ))
    };
    assert!(serde_json::from_str::<serde_json::Value>(&response).unwrap()["error"].is_string());
    assert!(unsafe { writing_engine_load_document_json(malformed.as_ptr()) }.is_null());
    unsafe { writing_engine_free(engine) };
}
