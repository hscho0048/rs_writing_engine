use std::collections::HashSet;

use writing_engine::geometry::Rect;
use writing_engine::history::command::Command;
use writing_engine::history::operation_log::OperationLog;
use writing_engine::input::pointer_state::PointerState;
use writing_engine::input::touch_blocker::{InputDisposition, TouchBlocker};
use writing_engine::render::render_layer::RenderLayerKind;
use writing_engine::stroke::stroke::Stroke;
use writing_engine::stroke::stroke_point::StrokePoint;
use writing_engine::{
    AudioRecording, DocumentData, EraserMode, InputEvent, InputEventType, OcrResult,
    PageViewRequest, PdfExportOptions, PointerType, StrokeStyle, StylusButton, ToolType,
    WorkspaceEngine, WritingEngine,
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

#[allow(clippy::too_many_arguments)]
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
fn explicitly_allowed_primary_touch_can_draw() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);

    let mut down = event(
        InputEventType::PointerDown,
        PointerType::Touch,
        10.0,
        10.0,
        1,
    );
    down.allow_touch_drawing = true;
    let mut move_event = event(
        InputEventType::PointerMove,
        PointerType::Touch,
        20.0,
        20.0,
        2,
    );
    move_event.allow_touch_drawing = true;
    let mut up = event(InputEventType::PointerUp, PointerType::Touch, 30.0, 30.0, 3);
    up.allow_touch_drawing = true;

    engine.handle_pointer_event(down);
    engine.handle_pointer_event(move_event);
    engine.handle_pointer_event(up);

    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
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
    large_touch.allow_touch_drawing = true;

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

// Parity guard for the native input overlay: it now carries the frontend's
// eraser sub-mode through OverlayRoute into `event.eraser_mode`. If that field
// is dropped (the old overlay bug), Stroke silently degrades to Partial. This
// asserts the two modes produce observably different packets, so the overlay's
// mode plumbing is meaningfully exercised at the engine boundary.
#[test]
fn stroke_eraser_removes_whole_stroke_without_replacement_fragments() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        700,
        10.0,
        100.0,
        1,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        700,
        160.0,
        100.0,
        2,
    ));
    let original_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        700,
        240.0,
        100.0,
        3,
    ));
    let original_id = original_packet.render_items[0].stroke_id.clone();

    let mut erase = tool_event(
        InputEventType::PointerDown,
        ToolType::Eraser,
        701,
        120.0,
        100.0,
        4,
    );
    erase.eraser_mode = EraserMode::Stroke;
    let erase_packet = engine.handle_pointer_event(erase);

    // Whole stroke gone...
    assert_eq!(erase_packet.deleted_stroke_ids, vec![original_id.clone()]);
    // ...and, unlike Partial, no split fragments are re-added.
    assert!(
        erase_packet.render_items.is_empty(),
        "stroke eraser must not emit replacement fragments"
    );
    assert!(!engine
        .document()
        .get_page("page_001")
        .unwrap()
        .strokes
        .iter()
        .any(|stroke| stroke.stroke_id == original_id));
}

#[test]
fn eraser_splits_sparse_segment_instead_of_deleting_whole_stroke() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        610,
        10.0,
        100.0,
        1,
    ));
    let original_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        610,
        110.0,
        100.0,
        2,
    ));
    let original_id = original_packet.render_items[0].stroke_id.clone();

    let erase_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Eraser,
        611,
        60.0,
        100.0,
        3,
    ));

    assert_eq!(erase_packet.deleted_stroke_ids, vec![original_id.clone()]);
    assert_eq!(erase_packet.render_items.len(), 2);
    assert!(erase_packet
        .render_items
        .iter()
        .all(|item| item.stroke_id != original_id));

    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 2);
    assert!(page.strokes.iter().all(|stroke| stroke.points.len() >= 2));
    assert!(!page
        .strokes
        .iter()
        .any(|stroke| stroke.stroke_id == original_id));

    engine.undo();
    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
    assert_eq!(page.strokes[0].stroke_id, original_id);
}

#[test]
fn partial_eraser_samples_move_path_and_removes_midpoint_remnant() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        612,
        10.0,
        100.0,
        1,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        612,
        120.0,
        100.0,
        2,
    ));
    let original_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        612,
        240.0,
        100.0,
        3,
    ));
    let original_id = original_packet.render_items[0].stroke_id.clone();

    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Eraser,
        613,
        80.0,
        100.0,
        4,
    ));
    let erase_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Eraser,
        613,
        160.0,
        100.0,
        5,
    ));

    assert!(!erase_packet.deleted_stroke_ids.is_empty());
    let page = engine.document().get_page("page_001").unwrap();
    assert!(!page
        .strokes
        .iter()
        .any(|stroke| stroke.stroke_id == original_id));
    assert!(page
        .strokes
        .iter()
        .all(|stroke| { stroke.bounding_box.right() < 78.0 || stroke.bounding_box.x > 162.0 }));
}

#[test]
fn stroke_eraser_deletes_entire_hit_stroke() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        620,
        10.0,
        100.0,
        1,
    ));
    let original_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        620,
        110.0,
        100.0,
        2,
    ));
    let original_id = original_packet.render_items[0].stroke_id.clone();

    let mut erase_event = tool_event(
        InputEventType::PointerDown,
        ToolType::Eraser,
        621,
        60.0,
        100.0,
        3,
    );
    erase_event.eraser_mode = EraserMode::Stroke;
    let erase_packet = engine.handle_pointer_event(erase_event);

    assert_eq!(erase_packet.deleted_stroke_ids, vec![original_id.clone()]);
    assert!(erase_packet.render_items.is_empty());
    assert!(engine
        .document()
        .get_page("page_001")
        .unwrap()
        .strokes
        .is_empty());

    engine.undo();
    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
    assert_eq!(page.strokes[0].stroke_id, original_id);
}

#[test]
fn production_pen_families_have_distinct_width_dynamics() {
    let tool_ranges = [
        (ToolType::Ballpoint, 700_u64),
        (ToolType::FountainPen, 710),
        (ToolType::Pencil, 720),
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
    let highlighter = ranges
        .iter()
        .find(|(tool, ..)| *tool == ToolType::Highlighter)
        .unwrap();

    assert!(ballpoint.2 > ballpoint.1);
    assert!(ballpoint.2 - ballpoint.1 < fountain.2 - fountain.1);
    assert!(fountain.2 > ballpoint.2);
    assert!(pencil.3 < 1.0);
    assert!((highlighter.2 - highlighter.1).abs() < 0.01);
}

#[test]
fn same_tool_pointer_event_preserves_configured_style() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::FountainPen);
    let mut style = StrokeStyle::pen("#101010", 9.0);
    style.pressure_enabled = true;
    style.smoothing_level = 0.0;
    engine.set_style(style);

    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::FountainPen,
        760,
        10.0,
        10.0,
        1,
    ));
    let packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::FountainPen,
        760,
        60.0,
        20.0,
        2,
    ));

    assert_eq!(packet.render_items[0].width, 9.0);
}

#[test]
fn lasso_selects_stroke_when_path_crosses_segment() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let original_packet = {
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerDown,
            ToolType::Pen,
            770,
            10.0,
            100.0,
            1,
        ));
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerMove,
            ToolType::Pen,
            770,
            220.0,
            100.0,
            2,
        ));
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerUp,
            ToolType::Pen,
            770,
            420.0,
            100.0,
            3,
        ))
    };
    let original_id = original_packet.render_items[0].stroke_id.clone();

    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Lasso,
        771,
        60.0,
        80.0,
        4,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Lasso,
        771,
        120.0,
        80.0,
        5,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Lasso,
        771,
        120.0,
        120.0,
        6,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerMove,
        ToolType::Lasso,
        771,
        60.0,
        120.0,
        7,
    ));
    let packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Lasso,
        771,
        60.0,
        80.0,
        8,
    ));

    assert_eq!(packet.selected_stroke_ids, vec![original_id]);
}

#[test]
fn selected_strokes_can_move_scale_recolor_and_undo() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let packet = {
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerDown,
            ToolType::Pen,
            780,
            100.0,
            100.0,
            1,
        ));
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerUp,
            ToolType::Pen,
            780,
            160.0,
            120.0,
            2,
        ))
    };
    let stroke_id = packet.render_items[0].stroke_id.clone();
    let original = engine.document().get_page("page_001").unwrap().strokes[0].clone();
    engine
        .document_mut()
        .get_page_mut("page_001")
        .unwrap()
        .selected_stroke_ids = vec![stroke_id.clone()];

    let move_packet = engine.translate_selection("page_001", 20.0, 10.0, 3);
    assert_eq!(move_packet.selected_stroke_ids, vec![stroke_id.clone()]);
    let moved = &engine.document().get_page("page_001").unwrap().strokes[0];
    assert!((moved.points[0].x - (original.points[0].x + 20.0)).abs() < 0.01);
    assert!((moved.points[0].y - (original.points[0].y + 10.0)).abs() < 0.01);

    engine.undo();
    let restored = &engine.document().get_page("page_001").unwrap().strokes[0];
    assert!((restored.points[0].x - original.points[0].x).abs() < 0.01);
    assert!((restored.points[0].y - original.points[0].y).abs() < 0.01);

    engine.set_selection_color("page_001", "#ff0000".to_string(), 4);
    assert_eq!(
        engine.document().get_page("page_001").unwrap().strokes[0]
            .style
            .color,
        "#ff0000"
    );
    engine.undo();
    assert_eq!(
        engine.document().get_page("page_001").unwrap().strokes[0]
            .style
            .color,
        original.style.color
    );

    engine.scale_selection("page_001", 100.0, 100.0, 1.5, 1.5, 5);
    let scaled = &engine.document().get_page("page_001").unwrap().strokes[0];
    assert!(scaled.style.width > original.style.width);
    assert!((scaled.points[1].x - 190.0).abs() < 0.01);
    engine.undo();
    let restored = &engine.document().get_page("page_001").unwrap().strokes[0];
    assert!((restored.style.width - original.style.width).abs() < 0.01);
    assert!((restored.points[1].x - original.points[1].x).abs() < 0.01);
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

    let mut plain_barrel_event = tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        611,
        90.0,
        100.0,
        4,
    );
    plain_barrel_event.stylus_button = Some(StylusButton::Barrel);

    let plain_barrel_packet = engine.handle_pointer_event(plain_barrel_event.clone());

    assert!(plain_barrel_packet.deleted_stroke_ids.is_empty());
    assert_eq!(plain_barrel_packet.render_items[0].tool_type, ToolType::Pen);

    plain_barrel_event.event_type = InputEventType::PointerCancel;
    engine.handle_pointer_event(plain_barrel_event);

    let mut erase_event = tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        612,
        90.0,
        100.0,
        5,
    );
    erase_event.stylus_button = Some(StylusButton::Barrel);
    erase_event.temporary_tool_type = Some(ToolType::Eraser);
    erase_event.temporary_tool_width = Some(24.0);

    let erase_packet = engine.handle_pointer_event(erase_event);

    assert_eq!(erase_packet.deleted_stroke_ids, vec![original_id]);

    let preview_packet = engine.handle_pointer_event(event(
        InputEventType::PointerDown,
        PointerType::Pen,
        250.0,
        250.0,
        6,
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

// ---------------------------------------------------------------------------
// Render vs. selection: rendering a page must never move the current page.
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// ClearPage / DeleteStroke `indices` field: backward compatibility + round-trip.
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// operation_log drain: bounded, and never required by persistence.
// ---------------------------------------------------------------------------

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

// ── Synchronized audio recording metadata ──────────────────────────────────

fn audio_event(
    event_type: InputEventType,
    x: f32,
    y: f32,
    timestamp: u64,
    time_ms: u64,
) -> InputEvent {
    let mut event = tool_event(event_type, ToolType::Pen, 700, x, y, timestamp);
    event.audio_session_id = Some("recording_test".to_string());
    event.audio_time_ms = Some(time_ms);
    event
}

#[test]
fn stroke_committed_during_recording_carries_audio_metadata() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);

    engine.handle_pointer_event(audio_event(InputEventType::PointerDown, 10.0, 10.0, 1, 1500));
    engine.handle_pointer_event(audio_event(InputEventType::PointerMove, 60.0, 10.0, 2, 1550));
    let packet =
        engine.handle_pointer_event(audio_event(InputEventType::PointerUp, 120.0, 10.0, 3, 1600));

    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
    let stroke = &page.strokes[0];
    assert_eq!(stroke.audio_session_id.as_deref(), Some("recording_test"));
    // Metadata is captured when the stroke starts (pointer down).
    assert_eq!(stroke.audio_time_ms, Some(1500));

    // RenderItem exposes the metadata for the frontend highlight/seek path.
    let item = packet
        .render_items
        .iter()
        .find(|item| !item.is_preview)
        .expect("commit packet has committed render item");
    assert_eq!(item.audio_session_id.as_deref(), Some("recording_test"));
    assert_eq!(item.audio_time_ms, Some(1500));
}

#[test]
fn undo_redo_preserves_audio_metadata() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);

    engine.handle_pointer_event(audio_event(InputEventType::PointerDown, 10.0, 10.0, 1, 2000));
    engine.handle_pointer_event(audio_event(InputEventType::PointerMove, 60.0, 10.0, 2, 2050));
    engine.handle_pointer_event(audio_event(InputEventType::PointerUp, 120.0, 10.0, 3, 2100));

    engine.undo();
    assert!(engine
        .document()
        .get_page("page_001")
        .unwrap()
        .strokes
        .is_empty());

    engine.redo();
    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
    assert_eq!(
        page.strokes[0].audio_session_id.as_deref(),
        Some("recording_test")
    );
    assert_eq!(page.strokes[0].audio_time_ms, Some(2000));
}

#[test]
fn partial_eraser_replacements_preserve_audio_metadata() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);

    engine.handle_pointer_event(audio_event(InputEventType::PointerDown, 10.0, 100.0, 1, 3000));
    engine.handle_pointer_event(audio_event(InputEventType::PointerMove, 80.0, 100.0, 2, 3040));
    engine.handle_pointer_event(audio_event(InputEventType::PointerMove, 160.0, 100.0, 3, 3080));
    engine.handle_pointer_event(audio_event(InputEventType::PointerUp, 240.0, 100.0, 4, 3120));

    let erase_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Eraser,
        701,
        120.0,
        100.0,
        5,
    ));
    assert!(!erase_packet.render_items.is_empty());

    let page = engine.document().get_page("page_001").unwrap();
    assert!(!page.strokes.is_empty(), "partial erase leaves fragments");
    for stroke in &page.strokes {
        assert_eq!(
            stroke.audio_session_id.as_deref(),
            Some("recording_test"),
            "replacement fragment keeps audio_session_id"
        );
        assert_eq!(
            stroke.audio_time_ms,
            Some(3000),
            "replacement fragment keeps audio_time_ms"
        );
    }
}

// ── Per-document audio recording management ─────────────────────────────────

fn sample_recording(recording_id: &str, title: &str) -> AudioRecording {
    AudioRecording {
        recording_id: recording_id.to_string(),
        document_id: "document_001".to_string(),
        title: title.to_string(),
        file_name: format!("{recording_id}.webm"),
        mime_type: "audio/webm".to_string(),
        created_at: 100,
        started_at_unix_ms: 1_000,
        duration_ms: 5_000,
    }
}

#[test]
fn upsert_audio_recording_appends_then_replaces_by_id() {
    let mut document = DocumentData::new("document_001", "Notebook", 720.0, 960.0);
    document.upsert_audio_recording(sample_recording("rec_a", "Recording 1"));
    document.upsert_audio_recording(sample_recording("rec_b", "Recording 2"));
    assert_eq!(document.audio_recordings.len(), 2);

    // Re-saving the same id replaces, never duplicates.
    let mut updated = sample_recording("rec_a", "Recording 1");
    updated.duration_ms = 9_999;
    document.upsert_audio_recording(updated);
    assert_eq!(document.audio_recordings.len(), 2);
    let stored = document
        .audio_recordings
        .iter()
        .find(|entry| entry.recording_id == "rec_a")
        .unwrap();
    assert_eq!(stored.duration_ms, 9_999);
}

#[test]
fn rename_audio_recording_updates_only_title() {
    let mut document = DocumentData::new("document_001", "Notebook", 720.0, 960.0);
    document.upsert_audio_recording(sample_recording("rec_a", "Recording 1"));
    let before = document.audio_recordings[0].clone();

    assert!(document.rename_audio_recording("rec_a", "Lecture intro"));
    let after = &document.audio_recordings[0];
    assert_eq!(after.title, "Lecture intro");
    // Everything else — especially the storage file name — is untouched.
    assert_eq!(after.file_name, before.file_name);
    assert_eq!(after.mime_type, before.mime_type);
    assert_eq!(after.duration_ms, before.duration_ms);
    assert_eq!(after.started_at_unix_ms, before.started_at_unix_ms);

    assert!(!document.rename_audio_recording("missing", "x"));
}

#[test]
fn remove_audio_recording_returns_entry_and_leaves_others() {
    let mut document = DocumentData::new("document_001", "Notebook", 720.0, 960.0);
    document.upsert_audio_recording(sample_recording("rec_a", "Recording 1"));
    document.upsert_audio_recording(sample_recording("rec_b", "Recording 2"));

    let removed = document.remove_audio_recording("rec_a").unwrap();
    assert_eq!(removed.file_name, "rec_a.webm");
    assert_eq!(document.audio_recordings.len(), 1);
    assert_eq!(document.audio_recordings[0].recording_id, "rec_b");

    assert!(document.remove_audio_recording("rec_a").is_none());
}

#[test]
fn audio_recording_without_title_deserializes_with_default() {
    // Recordings saved before rename support have no `title` field.
    let json = r#"{
        "recording_id": "rec_old",
        "document_id": "document_001",
        "file_name": "rec_old.webm",
        "mime_type": "audio/webm",
        "created_at": 1,
        "started_at_unix_ms": 2,
        "duration_ms": 3
    }"#;
    let recording: AudioRecording = serde_json::from_str(json).unwrap();
    assert_eq!(recording.title, "");
    assert_eq!(recording.recording_id, "rec_old");
}
