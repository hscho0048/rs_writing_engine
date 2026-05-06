use writing_engine::geometry::Rect;
use writing_engine::input::pointer_state::PointerState;
use writing_engine::input::touch_blocker::{InputDisposition, TouchBlocker};
use writing_engine::render::render_layer::RenderLayerKind;
use writing_engine::{
    InputEvent, InputEventType, OcrResult, PageViewRequest, PdfExportOptions, PointerType,
    StylusButton, ToolType, WorkspaceEngine, WritingEngine,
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

fn styled_tool_event(
    event_type: InputEventType,
    tool_type: ToolType,
    pressure: f32,
    tilt_x: f32,
    tilt_y: f32,
    pointer_id: u64,
    x: f32,
    y: f32,
    timestamp: u64,
) -> InputEvent {
    let mut event = tool_event(event_type, tool_type, pointer_id, x, y, timestamp);
    event.pressure = Some(pressure);
    event.tilt_x = Some(tilt_x);
    event.tilt_y = Some(tilt_y);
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
fn palm_rejection_classifies_large_touch_and_pen_overlap() {
    let mut large_touch = event(
        InputEventType::PointerDown,
        PointerType::Touch,
        10.0,
        10.0,
        1,
    );
    large_touch.contact_width = Some(48.0);
    large_touch.contact_height = Some(42.0);

    assert_eq!(
        TouchBlocker::classify(&large_touch, &PointerState::default(), true),
        InputDisposition::Palm
    );

    let mut pointer_state = PointerState::default();
    pointer_state.update(&event(
        InputEventType::PointerDown,
        PointerType::Pen,
        20.0,
        20.0,
        2,
    ));

    let touch = event(
        InputEventType::PointerDown,
        PointerType::Touch,
        30.0,
        30.0,
        3,
    );
    assert_eq!(
        TouchBlocker::classify(&touch, &pointer_state, true),
        InputDisposition::Palm
    );

    let mut second_touch = event(
        InputEventType::PointerDown,
        PointerType::Touch,
        40.0,
        40.0,
        4,
    );
    second_touch.is_primary = false;
    assert_eq!(
        TouchBlocker::classify(&second_touch, &PointerState::default(), true),
        InputDisposition::Gesture
    );
    assert_eq!(
        TouchBlocker::classify(&second_touch, &PointerState::default(), false),
        InputDisposition::NonPrimaryTouch
    );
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
fn production_pen_families_have_distinct_width_dynamics() {
    let tool_ranges = [
        (ToolType::Ballpoint, 700_u64),
        (ToolType::FountainPen, 710),
        (ToolType::Pencil, 720),
        (ToolType::Brush, 730),
        (ToolType::Highlighter, 740),
    ];
    let mut ranges = Vec::new();

    for (tool_type, pointer_id) in tool_ranges {
        let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
        engine.handle_pointer_event(styled_tool_event(
            InputEventType::PointerDown,
            tool_type.clone(),
            0.15,
            0.0,
            0.0,
            pointer_id,
            10.0,
            20.0,
            1,
        ));
        engine.handle_pointer_event(styled_tool_event(
            InputEventType::PointerMove,
            tool_type.clone(),
            1.0,
            38.0,
            12.0,
            pointer_id,
            42.0,
            34.0,
            12,
        ));
        let packet = engine.handle_pointer_event(styled_tool_event(
            InputEventType::PointerUp,
            tool_type.clone(),
            0.75,
            20.0,
            8.0,
            pointer_id,
            72.0,
            48.0,
            24,
        ));

        let item = &packet.render_items[0];
        let min = item
            .render_points
            .iter()
            .map(|point| point.width)
            .fold(f32::INFINITY, f32::min);
        let max = item
            .render_points
            .iter()
            .map(|point| point.width)
            .fold(f32::NEG_INFINITY, f32::max);
        ranges.push((tool_type, min, max, item.opacity));
    }

    let ballpoint = ranges
        .iter()
        .find(|(tool, ..)| *tool == ToolType::Ballpoint)
        .unwrap();
    let fountain = ranges
        .iter()
        .find(|(tool, ..)| *tool == ToolType::FountainPen)
        .unwrap();
    let pencil = ranges
        .iter()
        .find(|(tool, ..)| *tool == ToolType::Pencil)
        .unwrap();
    let brush = ranges
        .iter()
        .find(|(tool, ..)| *tool == ToolType::Brush)
        .unwrap();
    let highlighter = ranges
        .iter()
        .find(|(tool, ..)| *tool == ToolType::Highlighter)
        .unwrap();

    assert!(ballpoint.2 - ballpoint.1 < fountain.2 - fountain.1);
    assert!(fountain.2 > ballpoint.2);
    assert!(brush.2 > fountain.2);
    assert!(pencil.3 < 1.0);
    assert!((highlighter.2 - highlighter.1).abs() < 0.01);
}

#[test]
fn stylus_barrel_button_temporarily_uses_eraser() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        610,
        10.0,
        100.0,
        1,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        610,
        90.0,
        100.0,
        2,
    ));
    let original_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        610,
        170.0,
        100.0,
        3,
    ));
    let original_id = original_packet.render_items[0].stroke_id.clone();

    let mut erase_event = tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        611,
        90.0,
        100.0,
        4,
    );
    erase_event.stylus_button = Some(StylusButton::Barrel);

    let erase_packet = engine.handle_pointer_event(erase_event);

    assert_eq!(erase_packet.deleted_stroke_ids, vec![original_id]);

    let preview_packet = engine.handle_pointer_event(event(
        InputEventType::PointerDown,
        PointerType::Pen,
        250.0,
        250.0,
        5,
    ));
    assert_eq!(preview_packet.render_items[0].tool_type, ToolType::Pen);
}

#[test]
fn all_frontend_tools_have_testable_engine_behavior() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let writing_tools = [
        ToolType::Ballpoint,
        ToolType::FountainPen,
        ToolType::Pencil,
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
