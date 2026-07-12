use super::lasso::draw_lasso;
use super::*;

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
fn pen_preview_moves_emit_only_the_changed_tail() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);

    let down = engine.handle_pointer_event(event(
        InputEventType::PointerDown,
        PointerType::Pen,
        10.0,
        10.0,
        1,
    ));
    assert_eq!(down.render_items[0].points_start, None);

    let move_packet = engine.handle_pointer_event(event(
        InputEventType::PointerMove,
        PointerType::Pen,
        20.0,
        20.0,
        2,
    ));
    assert_eq!(move_packet.render_items[0].points_start, Some(1));
    assert_eq!(move_packet.render_items[0].points.len(), 1);
}

#[test]
fn pointer_cancel_discards_the_active_stroke() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);

    engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        42,
        10.0,
        10.0,
        1,
    ));
    engine.handle_pointer_event(tool_event(
        InputEventType::PointerCancel,
        ToolType::Pen,
        42,
        20.0,
        20.0,
        2,
    ));
    let packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        42,
        30.0,
        30.0,
        3,
    ));

    assert!(packet.render_items.is_empty());
    assert!(engine
        .document()
        .get_page("page_001")
        .unwrap()
        .strokes
        .is_empty());
    assert!(!engine.can_undo());
}

#[test]
fn pointer_leave_clears_terminal_pointer_state() {
    let mut state = PointerState::default();
    state.update(&event(
        InputEventType::PointerDown,
        PointerType::Pen,
        10.0,
        10.0,
        1,
    ));
    assert!(state.pen_active());
    state.update(&event(
        InputEventType::PointerLeave,
        PointerType::Pen,
        10.0,
        10.0,
        2,
    ));
    assert!(!state.pen_active());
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
