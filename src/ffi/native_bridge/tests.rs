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

/// Draw one short stroke and return the committed item.
fn commit_a_stroke(workspace: *mut crate::engine::workspace_engine::WorkspaceEngine) -> serde_json::Value {
    let mut committed = serde_json::Value::Null;
    for (event_type, x, timestamp) in [
        ("pointer_down", 40.0, 1),
        ("pointer_move", 90.0, 2),
        ("pointer_up", 140.0, 3),
    ] {
        let event = CString::new(format!(
            r#"{{"event_type":"{event_type}","document_id":"doc","page_id":"page_001","pointer_id":1,"pointer_type":"pen","x":{x},"y":40.0,"pressure":0.6,"timestamp":{timestamp},"scale":1.0,"offset_x":0.0,"offset_y":0.0,"is_primary":true}}"#
        ))
        .unwrap();
        let packet: serde_json::Value = serde_json::from_str(&unsafe {
            take_string(writing_workspace_handle_pointer_event_json(
                workspace,
                event.as_ptr(),
            ))
        })
        .unwrap();
        if let Some(item) = packet["render_items"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["is_preview"] == false))
        {
            committed = item.clone();
        }
    }
    committed
}

// `style` is optional, and absent means "what `set_tool` alone gives me": that
// tool's engine defaults. Requiring it made every embedder carry a copy of the
// preset table, which it could only get right by reading engine source — and a
// wrong copy drew believable ink that was not the engine's. So a bare tool push
// has to land the engine's own width, not the caller's guess and not the width
// the previous push left behind.
#[test]
fn workspace_c_abi_takes_a_tool_with_no_style_and_uses_that_tools_defaults() {
    let workspace = writing_workspace_create();
    let document_id = CString::new("doc").unwrap();
    unsafe {
        take_string(writing_workspace_open_new_document(
            workspace,
            document_id.as_ptr(),
            ptr::null(),
            1080.0,
            1920.0,
        ))
    };

    // A style first, so "absent" cannot pass by leaving earlier state in place:
    // the width below is neither the pencil's preset nor the engine's opening one.
    let seeded = CString::new(
        r##"{"tool": "pen", "style": {"color": "#ABCDEF", "width": 11.5, "opacity": 1.0,
             "blend_mode": "normal", "is_highlighter": false, "pressure_enabled": false,
             "tilt_enabled": false, "smoothing_level": 0.0}}"##,
    )
    .unwrap();
    unsafe {
        take_string(writing_workspace_set_tool_style_json(
            workspace,
            document_id.as_ptr(),
            seeded.as_ptr(),
        ))
    };
    assert_eq!(commit_a_stroke(workspace)["width"], 11.5, "the seed did not take");

    // No `style` key at all.
    let bare = CString::new(r#"{"tool": "pencil"}"#).unwrap();
    assert_eq!(
        unsafe {
            take_string(writing_workspace_set_tool_style_json(
                workspace,
                document_id.as_ptr(),
                bare.as_ptr(),
            ))
        },
        r#"{"ok":true}"#
    );
    let committed = commit_a_stroke(workspace);
    let defaults = crate::WritingEngine::default_style_for_tool(&crate::ToolType::Pencil);
    assert_eq!(committed["tool_type"], "pencil", "got {committed}");
    assert_eq!(committed["width"], defaults.width, "got {committed}");
    assert_eq!(committed["color"], defaults.color, "got {committed}");
    assert_eq!(committed["opacity"], defaults.opacity, "got {committed}");

    // `palm_rejection_ms` still rides along without a style.
    let window = CString::new(r#"{"tool": "pen", "palm_rejection_ms": 120}"#).unwrap();
    unsafe {
        take_string(writing_workspace_set_tool_style_json(
            workspace,
            document_id.as_ptr(),
            window.as_ptr(),
        ))
    };
    assert_eq!(
        unsafe { workspace.as_ref() }.unwrap().engine("doc").unwrap().palm_rejection_ms(),
        120
    );

    unsafe { writing_workspace_free(workspace) };
}

// The gap `writing_workspace_set_tool_style_json` exists to close: before it, a
// host confined to the C ABI drew with the pen defaults forever, because
// `InputEvent::tool_type` is informational and there was nothing else to say.
// So this pushes a tool the defaults are not, draws with it, and reads the tool
// and the width back off the committed item — the only place a caller can see
// that the push took.
#[test]
fn workspace_c_abi_pushes_a_tool_and_style_that_the_next_stroke_commits_with() {
    let workspace = writing_workspace_create();
    let document_id = CString::new("doc").unwrap();
    unsafe {
        take_string(writing_workspace_open_new_document(
            workspace,
            document_id.as_ptr(),
            ptr::null(),
            1080.0,
            1920.0,
        ))
    };

    // Deliberately not the highlighter's own default width either, so the
    // assertion cannot pass on a `set_tool` that ignored the style.
    let pushed_width = 19.5_f32;
    assert_ne!(
        pushed_width,
        crate::WritingEngine::default_style_for_tool(&crate::ToolType::Highlighter).width,
        "the test width must differ from the preset it would fall back to"
    );
    // Spelled out rather than serialized from a `StrokeStyle`, and character for
    // character the body documented in README.md and `canvases/_shared/writing_engine.h`
    // (only the width differs, because the documented 18.0 IS the highlighter
    // preset and could not tell `set_style` from `set_tool`'s reset). A doc that
    // drifts from the ABI, or a field that stops defaulting, fails here.
    // `r##`, not `r#`: a colour literal's `"#` would close a single-hash raw string.
    let request = CString::new(format!(
        r##"{{"tool": "highlighter",
              "style": {{"color": "#FFF176", "width": {pushed_width}, "opacity": 0.45,
                         "blend_mode": "multiply", "is_highlighter": true,
                         "pressure_enabled": false, "tilt_enabled": false,
                         "smoothing_level": 0.12}},
              "palm_rejection_ms": 250}}"##
    ))
    .unwrap();
    let pushed = unsafe {
        take_string(writing_workspace_set_tool_style_json(
            workspace,
            document_id.as_ptr(),
            request.as_ptr(),
        ))
    };
    assert_eq!(pushed, r#"{"ok":true}"#);

    let mut committed = serde_json::Value::Null;
    for (event_type, x, timestamp) in [
        ("pointer_down", 40.0, 1),
        ("pointer_move", 90.0, 2),
        ("pointer_up", 140.0, 3),
    ] {
        let event = CString::new(format!(
            r#"{{"event_type":"{event_type}","document_id":"doc","page_id":"page_001","pointer_id":1,"pointer_type":"pen","x":{x},"y":40.0,"pressure":0.6,"timestamp":{timestamp},"scale":1.0,"offset_x":0.0,"offset_y":0.0,"is_primary":true}}"#
        ))
        .unwrap();
        let packet: serde_json::Value = serde_json::from_str(&unsafe {
            take_string(writing_workspace_handle_pointer_event_json(
                workspace,
                event.as_ptr(),
            ))
        })
        .unwrap();
        if let Some(item) = packet["render_items"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["is_preview"] == false))
        {
            committed = item.clone();
        }
    }

    assert_eq!(committed["tool_type"], "highlighter", "got {committed}");
    assert_eq!(committed["width"], pushed_width, "got {committed}");
    // The palm window rides along on the same push and has no getter over the
    // ABI, so read it off the engine the handle points at.
    assert_eq!(
        unsafe { workspace.as_ref() }
            .unwrap()
            .engine("doc")
            .unwrap()
            .palm_rejection_ms(),
        250
    );

    // A bad target and a bad body answer like every other string-returning
    // export, rather than unwinding across the boundary.
    let missing = CString::new("nope").unwrap();
    let response = unsafe {
        take_string(writing_workspace_set_tool_style_json(
            workspace,
            missing.as_ptr(),
            request.as_ptr(),
        ))
    };
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&response).unwrap()["error"],
        "document not found: nope"
    );
    let malformed = CString::new("{").unwrap();
    let response = unsafe {
        take_string(writing_workspace_set_tool_style_json(
            workspace,
            document_id.as_ptr(),
            malformed.as_ptr(),
        ))
    };
    assert!(serde_json::from_str::<serde_json::Value>(&response).unwrap()["error"].is_string());
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&unsafe {
            take_string(writing_workspace_set_tool_style_json(
                ptr::null_mut(),
                document_id.as_ptr(),
                request.as_ptr(),
            ))
        })
        .unwrap()["error"],
        "null workspace"
    );

    unsafe { writing_workspace_free(workspace) };
}
