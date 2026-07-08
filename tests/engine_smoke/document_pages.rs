use super::*;

#[test]
fn loaded_document_advances_generated_stroke_ids() {
    let mut document = DocumentData::new("document_001", "Notebook", 1080.0, 1920.0);
    let existing = Stroke::new(
        "stroke_0000000000000099".to_string(),
        "page_001".to_string(),
        ToolType::Pen,
        StrokeStyle::pen("#000000", 2.0),
        vec![
            StrokePoint::new(20.0, 20.0, 1),
            StrokePoint::new(120.0, 20.0, 2),
        ],
        1,
    );
    document
        .get_page_mut("page_001")
        .unwrap()
        .add_stroke(existing.clone());

    let mut engine = WritingEngine::from_document(document);
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        909,
        30.0,
        80.0,
        10,
    ));
    let packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        909,
        160.0,
        80.0,
        11,
    ));

    let new_id = &packet.render_items[0].stroke_id;
    assert_ne!(new_id, &existing.stroke_id);
    assert!(new_id > &existing.stroke_id);

    let page = engine.document().get_page("page_001").unwrap();
    let unique_ids: HashSet<_> = page
        .strokes
        .iter()
        .map(|stroke| stroke.stroke_id.as_str())
        .collect();
    assert_eq!(unique_ids.len(), page.strokes.len());
}

#[test]
fn undo_removes_committed_stroke() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);

    engine.handle_pointer_event(event(
        InputEventType::PointerDown,
        PointerType::Pen,
        10.0,
        10.0,
        1,
    ));
    engine.handle_pointer_event(event(
        InputEventType::PointerUp,
        PointerType::Pen,
        30.0,
        30.0,
        2,
    ));
    engine.undo();

    let page = engine.document().get_page("page_001").unwrap();
    assert!(page.strokes.is_empty());
    assert!(engine.can_redo());
}

#[test]
fn ocr_result_is_searchable_with_location() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.apply_ocr_result(OcrResult {
        page_id: "page_001".to_string(),
        block_id: "block_001".to_string(),
        text: "Rust writing engine search".to_string(),
        confidence: 0.92,
        bbox: Rect::new(10.0, 20.0, 200.0, 30.0),
        stroke_ids: vec!["stroke_001".to_string()],
    });

    let results = engine.search_handwriting("writing");

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].page_id, "page_001");
    assert_eq!(results[0].bbox, Rect::new(10.0, 20.0, 200.0, 30.0));
    assert_eq!(results[0].match_ranges[0].start, 5);
}

#[test]
fn document_exports_as_pdf_bytes() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    engine.handle_pointer_event(event(
        InputEventType::PointerDown,
        PointerType::Pen,
        10.0,
        10.0,
        1,
    ));
    engine.handle_pointer_event(event(
        InputEventType::PointerUp,
        PointerType::Pen,
        30.0,
        30.0,
        2,
    ));
    engine.apply_ocr_result(OcrResult {
        page_id: "page_001".to_string(),
        block_id: "block_001".to_string(),
        text: "searchable text".to_string(),
        confidence: 0.9,
        bbox: Rect::new(10.0, 10.0, 120.0, 20.0),
        stroke_ids: Vec::new(),
    });

    let bytes = engine
        .export_pdf(PdfExportOptions::default())
        .expect("PDF export should succeed");
    let text = String::from_utf8_lossy(&bytes);

    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(text.contains("/Type /Page"));
    assert!(text.contains("/Contents"));
    assert!(text.contains("%%EOF"));
}

#[test]
fn workspace_routes_multiple_documents_and_two_page_rendering() {
    let mut workspace = WorkspaceEngine::new();
    workspace
        .open_new_document("doc_a", "Document A", 1080.0, 1920.0)
        .unwrap();
    workspace
        .open_new_document("doc_b", "Document B", 1080.0, 1920.0)
        .unwrap();
    workspace
        .add_page("doc_a", "page_002", 1080.0, 1920.0)
        .unwrap();

    let mut event = InputEvent::new(
        InputEventType::PointerDown,
        "doc_a",
        "page_001",
        700,
        PointerType::Pen,
        10.0,
        10.0,
        1,
    );
    event.tool_type = Some(ToolType::Pen);
    workspace.handle_pointer_event(event).unwrap();

    let event = InputEvent::new(
        InputEventType::PointerUp,
        "doc_a",
        "page_001",
        700,
        PointerType::Pen,
        40.0,
        40.0,
        2,
    );
    workspace.handle_pointer_event(event).unwrap();

    let pages = workspace
        .render_pages(&[
            PageViewRequest::new("doc_a", "page_001"),
            PageViewRequest::new("doc_a", "page_002"),
        ])
        .unwrap();

    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].document_id, "doc_a");
    assert_eq!(pages[0].page_id, "page_001");
    assert!(!pages[0].packet.render_items.is_empty());
    assert!(pages[1].packet.render_items.is_empty());
    assert_eq!(
        workspace.document_ids(),
        vec!["doc_a".to_string(), "doc_b".to_string()]
    );
}

#[test]
fn workspace_searches_across_open_documents() {
    let mut workspace = WorkspaceEngine::new();
    workspace
        .open_new_document("doc_a", "Document A", 1080.0, 1920.0)
        .unwrap();
    workspace
        .open_new_document("doc_b", "Document B", 1080.0, 1920.0)
        .unwrap();

    for document_id in ["doc_a", "doc_b"] {
        workspace
            .apply_ocr_result(
                document_id,
                OcrResult {
                    page_id: "page_001".to_string(),
                    block_id: format!("{document_id}_block"),
                    text: format!("{document_id} shared search text"),
                    confidence: 0.9,
                    bbox: Rect::new(10.0, 10.0, 100.0, 20.0),
                    stroke_ids: Vec::new(),
                },
            )
            .unwrap();
    }

    let results = workspace.search_all_documents(writing_engine::SearchQuery::new("shared"));

    assert_eq!(results.len(), 2);
    assert!(results.iter().any(|result| result.document_id == "doc_a"));
    assert!(results.iter().any(|result| result.document_id == "doc_b"));
}

#[test]
fn render_page_does_not_change_current_page() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let first_page = engine.current_page_id().to_string();

    // add_page deliberately selects the new page (it is an explicit user action).
    engine.add_page("page_002", 1080.0, 1920.0);
    assert_eq!(engine.current_page_id(), "page_002");

    // Rendering the OTHER page returns that page's packet but must not re-select it.
    let packet = engine.render_page(&first_page);
    assert_eq!(packet.page_id, first_page);
    assert_eq!(
        engine.current_page_id(),
        "page_002",
        "render_page must not mutate the current page"
    );
}

#[test]
fn render_page_miss_stamps_requested_page_not_current() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    // Requesting a non-existent page must echo the requested id, not leak the
    // current page id into the render slot.
    let packet = engine.render_page("page_missing");
    assert_eq!(packet.page_id, "page_missing");
    assert_eq!(engine.current_page_id(), "page_001");
}

#[test]
fn set_current_page_does_change_current_page() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let first_page = engine.current_page_id().to_string();
    engine.add_page("page_002", 1080.0, 1920.0);
    assert_eq!(engine.current_page_id(), "page_002");

    // set_current_page is the ONLY explicit selection path and must move it.
    engine.set_current_page(&first_page);
    assert_eq!(engine.current_page_id(), first_page);
}

#[test]
fn workspace_render_pages_batch_does_not_change_current_page() {
    let mut workspace = WorkspaceEngine::new();
    workspace
        .open_new_document("doc_a", "Document A", 1080.0, 1920.0)
        .unwrap();
    workspace
        .add_page("doc_a", "page_002", 1080.0, 1920.0)
        .unwrap();

    let current_before = workspace
        .engine("doc_a")
        .unwrap()
        .current_page_id()
        .to_string();
    assert_eq!(current_before, "page_002");

    // Batch rendering (thumbnails / multi-page views) must be a pure read.
    let results = workspace
        .render_pages(&[
            PageViewRequest::new("doc_a", "page_001"),
            PageViewRequest::new("doc_a", "page_002"),
        ])
        .unwrap();
    assert_eq!(results.len(), 2);

    assert_eq!(
        workspace.engine("doc_a").unwrap().current_page_id(),
        "page_002",
        "render_pages batch must not mutate the current page"
    );
}

#[test]
fn rendering_records_no_history() {
    // Renders write to neither the undo stack nor the operation log, so passive
    // rendering cannot accumulate entries no matter how often it runs.
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    assert!(!engine.can_undo());
    for _ in 0..100 {
        engine.render_current_page();
        engine.render_page("page_001");
    }
    assert!(
        !engine.can_undo(),
        "rendering must not record any undoable operation"
    );
}

#[test]
fn clear_page_without_indices_deserializes_for_old_logs() {
    // Pre-change serialized form (no `indices` key) must still load.
    let json = r#"{"type":"clear_page","page_id":"page_001","strokes":[]}"#;
    let command: Command = serde_json::from_str(json).unwrap();
    match command {
        Command::ClearPage {
            page_id,
            strokes,
            indices,
        } => {
            assert_eq!(page_id, "page_001");
            assert!(strokes.is_empty());
            assert!(indices.is_empty(), "missing indices must default to empty");
        }
        other => panic!("expected ClearPage, got {other:?}"),
    }
}

#[test]
fn clear_page_with_indices_roundtrips() {
    let command = Command::ClearPage {
        page_id: "page_001".to_string(),
        strokes: Vec::new(),
        indices: vec![2, 0, 1],
    };
    let json = serde_json::to_string(&command).unwrap();
    let restored: Command = serde_json::from_str(&json).unwrap();
    assert_eq!(command, restored);
    match restored {
        Command::ClearPage { indices, .. } => assert_eq!(indices, vec![2, 0, 1]),
        other => panic!("expected ClearPage, got {other:?}"),
    }
}

#[test]
fn delete_stroke_without_indices_deserializes_for_old_logs() {
    let json = r#"{"type":"delete_stroke","page_id":"page_001","strokes":[]}"#;
    let command: Command = serde_json::from_str(json).unwrap();
    match command {
        Command::DeleteStroke { indices, .. } => {
            assert!(indices.is_empty(), "missing indices must default to empty");
        }
        other => panic!("expected DeleteStroke, got {other:?}"),
    }
}

#[test]
fn operation_log_drains_oldest_beyond_cap() {
    // MAX_OPERATIONS is 2000; push past it and confirm the oldest are dropped
    // while the newest are retained.
    let mut log = OperationLog::default();
    for index in 0..2050u64 {
        log.push(
            Command::AddPage {
                page_id: format!("page_{index}"),
            },
            index,
        );
    }
    assert_eq!(log.operations.len(), 2000, "log must stay bounded");

    match &log.operations.first().unwrap().command {
        Command::AddPage { page_id } => assert_eq!(page_id, "page_50"),
        other => panic!("unexpected oldest command {other:?}"),
    }
    match &log.operations.last().unwrap().command {
        Command::AddPage { page_id } => assert_eq!(page_id, "page_2049"),
        other => panic!("unexpected newest command {other:?}"),
    }
}

#[test]
fn document_persistence_is_independent_of_operation_log() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    // Draw a stroke: this both persists content and pushes an operation_log entry.
    engine.handle_pointer_event(event(
        InputEventType::PointerDown,
        PointerType::Pen,
        10.0,
        10.0,
        1,
    ));
    engine.handle_pointer_event(event(
        InputEventType::PointerMove,
        PointerType::Pen,
        20.0,
        20.0,
        2,
    ));
    engine.handle_pointer_event(event(
        InputEventType::PointerUp,
        PointerType::Pen,
        30.0,
        30.0,
        3,
    ));

    let json = engine.save_document_json().unwrap();
    // The saved document must not carry the operation log at all.
    assert!(
        !json.contains("\"operations\"") && !json.contains("operation_0"),
        "save payload must not include the operation log"
    );

    // And it round-trips into a working document regardless of log state.
    let restored = WritingEngine::load_document_json(&json).unwrap();
    let restored_strokes: usize = restored
        .document()
        .pages
        .iter()
        .map(|page| page.strokes.len())
        .sum();
    let original_strokes: usize = engine
        .document()
        .pages
        .iter()
        .map(|page| page.strokes.len())
        .sum();
    assert_eq!(restored_strokes, original_strokes);
    assert!(original_strokes > 0, "expected the drawn stroke to persist");
}

#[test]
fn soft_delete_then_restore_preserves_physical_page_order() {
    use writing_engine::storage::page_data::PageData;

    let mut document = DocumentData::new("document_001", "Trash Test", 720.0, 960.0);
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    document.pages.push(PageData::new("page_003", 720.0, 960.0));
    let mut engine = WritingEngine::from_document(document);

    let position = |engine: &WritingEngine, id: &str| {
        engine
            .document()
            .pages
            .iter()
            .position(|page| page.page_id == id)
    };

    assert!(engine.soft_delete_page("page_002"));
    // The deleted page keeps its slot among ALL pages: this is the invariant
    // the physical PDF page mapping (document_page_number) relies on.
    assert_eq!(position(&engine, "page_002"), Some(1));
    assert!(engine.document().pages[1].is_deleted);
    assert!(engine.document().get_page("page_002").is_none());

    assert!(
        !engine.restore_page("page_999"),
        "unknown id must be a no-op"
    );
    assert!(
        !engine.restore_page("page_001"),
        "restoring a live page must be a no-op"
    );
    assert!(engine.restore_page("page_002"));
    assert!(
        !engine.restore_page("page_002"),
        "repeated restore must be a no-op"
    );
    assert_eq!(position(&engine, "page_002"), Some(1));
    assert!(engine.document().get_page("page_002").is_some());
}
