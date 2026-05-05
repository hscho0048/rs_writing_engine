use writing_engine::geometry::Rect;
use writing_engine::render::render_layer::RenderLayerKind;
use writing_engine::{
    InputEvent, InputEventType, OcrResult, PageViewRequest, PdfExportOptions, PointerType,
    ToolType, WorkspaceEngine, WritingEngine,
};

fn event(
    event_type: InputEventType,
    pointer_type: PointerType,
    x: f32,
    y: f32,
    timestamp: u64,
) -> InputEvent {
    InputEvent::new(
        event_type,
        "document_001",
        "page_001",
        1,
        pointer_type,
        x,
        y,
        timestamp,
    )
}

fn tool_event(
    event_type: InputEventType,
    tool_type: ToolType,
    pointer_id: u64,
    x: f32,
    y: f32,
    timestamp: u64,
) -> InputEvent {
    let mut event = InputEvent::new(
        event_type,
        "document_001",
        "page_001",
        pointer_id,
        PointerType::Pen,
        x,
        y,
        timestamp,
    );
    event.tool_type = Some(tool_type);
    event
}

fn pressure_event(
    event_type: InputEventType,
    pressure: f32,
    pointer_id: u64,
    x: f32,
    y: f32,
    timestamp: u64,
) -> InputEvent {
    let mut event = tool_event(event_type, ToolType::Pen, pointer_id, x, y, timestamp);
    event.pressure = Some(pressure);
    event.tilt_x = Some(25.0);
    event.tilt_y = Some(8.0);
    event
}

#[test]
fn pen_stroke_is_committed_on_pointer_up() {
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

    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
    assert!(engine.can_undo());
}

#[test]
fn touch_input_is_blocked_outside_gesture_mode() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);

    engine.handle_pointer_event(event(
        InputEventType::PointerDown,
        PointerType::Touch,
        10.0,
        10.0,
        1,
    ));
    engine.handle_pointer_event(event(
        InputEventType::PointerMove,
        PointerType::Touch,
        20.0,
        20.0,
        2,
    ));
    engine.handle_pointer_event(event(
        InputEventType::PointerUp,
        PointerType::Touch,
        30.0,
        30.0,
        3,
    ));

    let page = engine.document().get_page("page_001").unwrap();
    assert!(page.strokes.is_empty());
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
fn render_points_include_pressure_tilt_and_effective_width() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.handle_pointer_event(pressure_event(
        InputEventType::PointerDown,
        0.2,
        500,
        10.0,
        10.0,
        1,
    ));
    engine.handle_pointer_event(pressure_event(
        InputEventType::PointerMove,
        1.0,
        500,
        30.0,
        20.0,
        2,
    ));
    let packet = engine.handle_pointer_event(pressure_event(
        InputEventType::PointerUp,
        1.0,
        500,
        60.0,
        30.0,
        3,
    ));

    let item = &packet.render_items[0];
    assert_eq!(item.render_points.len(), item.points.len());
    assert!(item.render_points[0].width < item.render_points[1].width);
    assert_eq!(item.render_points[0].tilt_x, 25.0);
}

#[test]
fn eraser_splits_stroke_and_undo_restores_original() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        600,
        10.0,
        100.0,
        1,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        600,
        80.0,
        100.0,
        2,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        600,
        160.0,
        100.0,
        3,
    ));
    let original_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        600,
        240.0,
        100.0,
        4,
    ));
    let original_id = original_packet.render_items[0].stroke_id.clone();

    let erase_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Eraser,
        601,
        80.0,
        100.0,
        5,
    ));

    assert_eq!(erase_packet.deleted_stroke_ids, vec![original_id.clone()]);
    assert!(!erase_packet.render_items.is_empty());
    assert!(!engine
        .document()
        .get_page("page_001")
        .unwrap()
        .strokes
        .iter()
        .any(|stroke| stroke.stroke_id == original_id));

    engine.undo();

    assert!(engine
        .document()
        .get_page("page_001")
        .unwrap()
        .strokes
        .iter()
        .any(|stroke| stroke.stroke_id == original_id));
}

#[test]
fn all_frontend_tools_have_testable_engine_behavior() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let writing_tools = [
        ToolType::Pen,
        ToolType::Pencil,
        ToolType::Marker,
        ToolType::Highlighter,
        ToolType::Brush,
        ToolType::Shape,
    ];

    for (index, tool_type) in writing_tools.iter().cloned().enumerate() {
        let y = 80.0 + index as f32 * 40.0;
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerDown,
            tool_type.clone(),
            index as u64 + 10,
            100.0,
            y,
            index as u64 * 10 + 1,
        ));
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerMove,
            tool_type.clone(),
            index as u64 + 10,
            150.0,
            y + 8.0,
            index as u64 * 10 + 2,
        ));
        let packet = engine.handle_pointer_event(tool_event(
            InputEventType::PointerUp,
            tool_type,
            index as u64 + 10,
            210.0,
            y + 16.0,
            index as u64 * 10 + 3,
        ));

        assert_eq!(packet.render_items.len(), 1);
        assert!(!packet.render_items[0].is_preview);
    }

    let text_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Text,
        100,
        320.0,
        120.0,
        1000,
    ));
    assert_eq!(text_packet.render_items[0].layer, RenderLayerKind::Text);

    let lasso_packet = draw_lasso(&mut engine);
    assert!(!lasso_packet.selected_stroke_ids.is_empty());

    let erase_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Eraser,
        200,
        150.0,
        88.0,
        2000,
    ));

    assert!(!erase_packet.deleted_stroke_ids.is_empty());
    let page = engine.document().get_page("page_001").unwrap();
    assert!(!page
        .strokes
        .iter()
        .any(|stroke| stroke.stroke_id == erase_packet.deleted_stroke_ids[0]));
}

fn draw_lasso(engine: &mut WritingEngine) -> writing_engine::RenderPacket {
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Lasso,
        300,
        70.0,
        60.0,
        3000,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Lasso,
        300,
        250.0,
        60.0,
        3001,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Lasso,
        300,
        250.0,
        170.0,
        3002,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Lasso,
        300,
        70.0,
        170.0,
        3003,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Lasso,
        300,
        70.0,
        60.0,
        3004,
    ))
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
