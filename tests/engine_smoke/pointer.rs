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
    assert_eq!(move_packet.render_items[0].render_points.len(), 1);
}

#[test]
fn pointer_cancel_discards_the_active_stroke() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);

    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        42,
        10.0,
        10.0,
        1,
    ));
    engine.send(tool_event(
        InputEventType::PointerCancel,
        ToolType::Pen,
        42,
        20.0,
        20.0,
        2,
    ));
    let packet = engine.send(tool_event(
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
fn touch_input_is_blocked_by_default() {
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
    let mut fingertip_touch = event(
        InputEventType::PointerDown,
        PointerType::Touch,
        10.0,
        10.0,
        1,
    );
    fingertip_touch.contact_width = Some(48.0);
    fingertip_touch.contact_height = Some(42.0);
    fingertip_touch.allow_touch_drawing = true;

    assert_eq!(
        TouchBlocker::classify(&fingertip_touch, &PointerState::default(), 0),
        InputDisposition::Draw
    );

    let mut large_touch = event(
        InputEventType::PointerDown,
        PointerType::Touch,
        10.0,
        10.0,
        1,
    );
    large_touch.contact_width = Some(72.0);
    large_touch.contact_height = Some(68.0);
    large_touch.allow_touch_drawing = true;

    assert_eq!(
        TouchBlocker::classify(&large_touch, &PointerState::default(), 0),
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
        TouchBlocker::classify(&touch, &pointer_state, 0),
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
        TouchBlocker::classify(&second_touch, &PointerState::default(), 0),
        InputDisposition::NonPrimaryTouch
    );
}

// v2-3: the "lone touch too soon after a pen lift is the writer's hand settling
// back onto the page" gate used to live in the host
// (editor-pointer-utils.js shouldSuppressTouchAfterPen). These are that
// function's own scenarios, replayed against the engine: same inputs, same
// accept/reject answer.
#[test]
fn palm_window_suppresses_a_lone_touch_just_after_pen_up() {
    const WINDOW_MS: u32 = 200;

    let mut pointer_state = PointerState::default();
    pointer_state.update(&event(
        InputEventType::PointerDown,
        PointerType::Pen,
        20.0,
        20.0,
        900,
    ));
    pointer_state.update(&event(
        InputEventType::PointerUp,
        PointerType::Pen,
        20.0,
        20.0,
        1000,
    ));
    assert_eq!(pointer_state.since_pen_up(1100), Some(100));

    let touch_at = |timestamp: u64| {
        let mut touch = event(
            InputEventType::PointerDown,
            PointerType::Touch,
            30.0,
            30.0,
            timestamp,
        );
        touch.allow_touch_drawing = true;
        touch
    };

    // 100ms after the lift: inside the window, suppressed.
    assert_eq!(
        TouchBlocker::classify(&touch_at(1100), &pointer_state, WINDOW_MS),
        InputDisposition::Palm
    );
    // Exactly at the window: half-open, so already allowed.
    assert_eq!(
        TouchBlocker::classify(&touch_at(1200), &pointer_state, WINDOW_MS),
        InputDisposition::Draw
    );
    // Well past it: allowed.
    assert_eq!(
        TouchBlocker::classify(&touch_at(1300), &pointer_state, WINDOW_MS),
        InputDisposition::Draw
    );
    // A zero window disables the gate entirely.
    assert_eq!(
        TouchBlocker::classify(&touch_at(1100), &pointer_state, 0),
        InputDisposition::Draw
    );
    // No pen has lifted yet: nothing to be too soon after.
    assert_eq!(
        TouchBlocker::classify(&touch_at(1100), &PointerState::default(), WINDOW_MS),
        InputDisposition::Draw
    );
}

// The adaptive half of the gate: a second finger is a deliberate pan/zoom, never
// a palm, so it is let through even inside the window.
#[test]
fn palm_window_never_suppresses_a_second_finger() {
    let mut pointer_state = PointerState::default();
    pointer_state.update(&event(
        InputEventType::PointerUp,
        PointerType::Pen,
        20.0,
        20.0,
        1000,
    ));
    // A pen-up for a pointer that was never down must not arm the window.
    assert_eq!(pointer_state.since_pen_up(1100), None);

    pointer_state.update(&event(
        InputEventType::PointerDown,
        PointerType::Pen,
        20.0,
        20.0,
        900,
    ));
    pointer_state.update(&event(
        InputEventType::PointerUp,
        PointerType::Pen,
        20.0,
        20.0,
        1000,
    ));

    let mut second_touch = event(
        InputEventType::PointerDown,
        PointerType::Touch,
        40.0,
        40.0,
        1100,
    );
    second_touch.is_primary = false;
    assert_eq!(
        TouchBlocker::classify(&second_touch, &pointer_state, 200),
        InputDisposition::NonPrimaryTouch
    );
}

// v2-3 regression: the engine no longer takes the tool off the event, so a style
// pushed immediately before pen-down must be the one the stroke commits with.
// Before this, every event synced the tool, and set_tool reset the style to that
// tool's defaults — which is why the host had to re-send the style per stroke.
#[test]
fn a_style_pushed_right_before_pen_down_is_the_one_committed() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);

    let mut style = StrokeStyle::pen("#FF00AA", 9.5);
    style.opacity = 0.42;
    engine.set_style(style);

    // The event still carries tool_type (haptics/diagnostics read it); it must
    // no longer clobber the pushed style.
    let mut down = event(
        InputEventType::PointerDown,
        PointerType::Pen,
        10.0,
        10.0,
        1,
    );
    down.tool_type = Some(ToolType::Pen);
    engine.handle_pointer_event(down);
    let mut up = event(InputEventType::PointerUp, PointerType::Pen, 30.0, 30.0, 2);
    up.tool_type = Some(ToolType::Pen);
    engine.handle_pointer_event(up);

    let page = engine.document().get_page("page_001").unwrap();
    let stroke = page.strokes.last().expect("stroke committed");
    assert_eq!(stroke.style.color, "#FF00AA");
    assert_eq!(stroke.style.width, 9.5);
    assert_eq!(stroke.style.opacity, 0.42);
}

// The tool itself is canonical engine state now: an event naming a different
// tool does not switch it.
#[test]
fn an_event_cannot_change_the_engines_tool() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Highlighter);

    let mut down = event(
        InputEventType::PointerDown,
        PointerType::Pen,
        10.0,
        10.0,
        1,
    );
    down.tool_type = Some(ToolType::Eraser);
    engine.handle_pointer_event(down);

    assert_eq!(engine.current_tool(), &ToolType::Highlighter);
}

// …but the stylus-button remap still is per-event, and still wins for the events
// that carry it.
#[test]
fn a_temporary_stylus_button_remap_still_applies() {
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
        60.0,
        10.0,
        2,
    ));
    assert_eq!(
        engine.document().get_page("page_001").unwrap().strokes.len(),
        1
    );

    // Same pen, side button held: erases instead of inking, and the engine's own
    // tool is unchanged afterwards.
    for (event_type, x, timestamp) in [
        (InputEventType::PointerDown, 10.0_f32, 3_u64),
        (InputEventType::PointerMove, 35.0, 4),
        (InputEventType::PointerUp, 60.0, 5),
    ] {
        let mut erase = event(event_type, PointerType::Pen, x, 10.0, timestamp);
        erase.temporary_tool_type = Some(ToolType::Eraser);
        erase.temporary_tool_width = Some(40.0);
        erase.eraser_mode = EraserMode::Stroke;
        erase.stylus_button = Some(StylusButton::Barrel);
        engine.handle_pointer_event(erase);
    }

    assert_eq!(engine.current_tool(), &ToolType::Pen);
    let page = engine.document().get_page("page_001").unwrap();
    assert!(
        page.strokes.is_empty(),
        "the barrel-button eraser must have removed the stroke, got {} left",
        page.strokes.len()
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
        engine.send(styled_tool_event(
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
        engine.send(styled_tool_event(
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
        let packet = engine.send(styled_tool_event(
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

    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::FountainPen,
        760,
        10.0,
        10.0,
        1,
    ));
    let packet = engine.send(tool_event(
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
    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        610,
        10.0,
        100.0,
        1,
    ));
    engine.send(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        610,
        90.0,
        100.0,
        2,
    ));
    let original_packet = engine.send(tool_event(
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
        engine.send(tool_event(
            InputEventType::PointerDown,
            tool_type.clone(),
            index as u64 + 10,
            100.0,
            y,
            index as u64 * 10 + 1,
        ));
        engine.send(tool_event(
            InputEventType::PointerMove,
            tool_type.clone(),
            index as u64 + 10,
            150.0,
            y + 8.0,
            index as u64 * 10 + 2,
        ));
        let packet = engine.send(tool_event(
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

    let text_packet = engine.send(tool_event(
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

    let erase_packet = engine.send(tool_event(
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

// Host-side preview caching (Tauri library_commands.rs) reads the engine
// revision and whether a stroke's tessellation is already computed.
#[test]
fn revision_and_tessellation_fill_are_observable() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    let before = engine.revision();
    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 10.0, 10.0, 1));
    engine.handle_pointer_event(event(InputEventType::PointerMove, PointerType::Pen, 40.0, 30.0, 2));
    engine.handle_pointer_event(event(InputEventType::PointerUp, PointerType::Pen, 80.0, 50.0, 3));
    assert!(engine.revision() > before);

    let page = engine.document().get_page("page_001").unwrap().clone();
    // A clone starts with an empty cache; rendering fills it.
    assert!(!page.strokes[0].tessellation.is_filled());
    writing_engine::RenderPacket::full_page_of(&page, 0);
    assert!(page.strokes[0].tessellation.is_filled());
}
