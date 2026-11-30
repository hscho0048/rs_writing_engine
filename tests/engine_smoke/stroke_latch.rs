//! The tool a stroke starts with owns that stroke, and input the host should
//! never send cannot wedge the engine.
//!
//! The engine dispatches each pointer event to a tool handler, but the state a
//! stroke is being built in belongs to whichever tool was current at pen-down.
//! Resolving the tool per event let a mid-stroke change re-route ink already
//! being drawn: the barrel button (both hosts resend `temporary_tool_type` on
//! every event of the affected stroke, not just the first) and a host
//! `set_tool` / `set_tool_style` push — the two-handed gesture of resting the
//! pen on the page while the other hand taps the toolbar.

use super::*;

/// A committed stroke lying across y=50, so a stray eraser event during a later
/// stroke shows up as a deletion rather than having to be inferred.
fn committed_stroke_across_the_path(engine: &mut WritingEngine) -> String {
    engine.set_tool(ToolType::Pen);
    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 0.0, 50.0, 1));
    engine.handle_pointer_event(event(InputEventType::PointerUp, PointerType::Pen, 200.0, 50.0, 2));
    engine
        .document()
        .get_page("page_001")
        .unwrap()
        .strokes
        .last()
        .expect("a committed stroke")
        .stroke_id
        .clone()
}

fn barrel_eraser_event(event_type: InputEventType, x: f32, y: f32, timestamp: u64) -> InputEvent {
    let mut remap = event(event_type, PointerType::Pen, x, y, timestamp);
    remap.stylus_button = Some(StylusButton::Barrel);
    remap.temporary_tool_type = Some(ToolType::Eraser);
    remap.temporary_tool_width = Some(24.0);
    remap.eraser_mode = EraserMode::Stroke;
    remap
}

fn stroke_xs(stroke: &Stroke) -> Vec<f32> {
    stroke.points.iter().map(|point| point.x).collect()
}

#[test]
fn a_barrel_button_pressed_mid_stroke_cannot_re_route_the_stroke() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let existing = committed_stroke_across_the_path(&mut engine);

    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 0.0, 0.0, 10));
    engine.handle_pointer_event(event(InputEventType::PointerMove, PointerType::Pen, 50.0, 20.0, 11));
    // The button goes down mid-stroke, right over the committed stroke.
    let remapped = engine.handle_pointer_event(barrel_eraser_event(
        InputEventType::PointerMove,
        100.0,
        50.0,
        12,
    ));
    assert!(
        remapped.deleted_stroke_ids.is_empty(),
        "a button pressed mid-stroke must not erase, got {:?}",
        remapped.deleted_stroke_ids
    );
    engine.handle_pointer_event(event(InputEventType::PointerMove, PointerType::Pen, 150.0, 80.0, 13));
    engine.handle_pointer_event(event(InputEventType::PointerUp, PointerType::Pen, 200.0, 100.0, 14));

    let page = engine.document().get_page("page_001").unwrap();
    assert!(
        page.strokes.iter().any(|stroke| stroke.stroke_id == existing),
        "the stroke under the tip must survive"
    );
    let drawn = page.strokes.last().expect("the pen stroke committed");
    assert_eq!(drawn.tool_type, ToolType::Pen);
    // Every sample is in the stroke, including the one the button was held for —
    // that sample used to be routed to the eraser and dropped from the ink.
    assert_eq!(stroke_xs(drawn), vec![0.0, 50.0, 100.0, 150.0, 200.0]);
}

#[test]
fn a_barrel_button_held_from_pen_down_still_erases() {
    // The latch decides at pen-down, so the button's intended use — press it,
    // then wipe over the ink you want gone — is unchanged.
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let existing = committed_stroke_across_the_path(&mut engine);

    let erased = engine.handle_pointer_event(barrel_eraser_event(
        InputEventType::PointerDown,
        100.0,
        50.0,
        10,
    ));
    assert_eq!(erased.deleted_stroke_ids, vec![existing]);

    // Releasing the button mid-gesture does not hand the rest back to the pen.
    engine.handle_pointer_event(event(InputEventType::PointerMove, PointerType::Pen, 120.0, 50.0, 11));
    engine.handle_pointer_event(event(InputEventType::PointerUp, PointerType::Pen, 140.0, 50.0, 12));
    assert!(
        engine.document().get_page("page_001").unwrap().strokes.is_empty(),
        "releasing the button mid-erase must not commit a pen stroke"
    );
    assert_eq!(engine.current_tool(), &ToolType::Pen, "canonical tool restored");
}

#[test]
fn a_tool_change_during_a_stroke_applies_to_the_next_stroke() {
    // The host may call set_tool whenever it likes; that is the v2-3 contract.
    // Every tool it can switch to used to eat the stroke in flight in its own
    // way: Eraser deleted the ink under the tip and dropped the wet stroke,
    // Lasso consumed the stroke's own points as a selection path.
    for interrupting_tool in [
        ToolType::Eraser,
        ToolType::Lasso,
        ToolType::Text,
        ToolType::Shape,
    ] {
        let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
        let existing = committed_stroke_across_the_path(&mut engine);

        engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 0.0, 0.0, 10));
        engine.handle_pointer_event(event(InputEventType::PointerMove, PointerType::Pen, 50.0, 20.0, 11));
        // The other hand taps the toolbar while the pen rests on the page.
        engine.set_tool(interrupting_tool.clone());
        engine.handle_pointer_event(event(InputEventType::PointerMove, PointerType::Pen, 100.0, 50.0, 12));
        let committed = engine.handle_pointer_event(event(
            InputEventType::PointerUp,
            PointerType::Pen,
            200.0,
            100.0,
            13,
        ));

        let page = engine.document().get_page("page_001").unwrap();
        assert!(
            page.strokes.iter().any(|stroke| stroke.stroke_id == existing),
            "[{interrupting_tool:?}] the committed stroke under the tip must survive"
        );
        let drawn = page
            .strokes
            .iter()
            .find(|stroke| stroke.stroke_id != existing)
            .unwrap_or_else(|| panic!("[{interrupting_tool:?}] the pen stroke must commit"));
        assert_eq!(drawn.tool_type, ToolType::Pen, "[{interrupting_tool:?}]");
        assert_eq!(
            stroke_xs(drawn),
            vec![0.0, 50.0, 100.0, 200.0],
            "[{interrupting_tool:?}] every sample belongs to the stroke"
        );
        assert!(
            committed.deleted_stroke_ids.is_empty() && committed.discarded_stroke_ids.is_empty(),
            "[{interrupting_tool:?}] the stroke must commit, not vanish"
        );

        // The push was not refused, only deferred: it is the next stroke's tool.
        assert_eq!(engine.current_tool(), &interrupting_tool);
        engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 400.0, 400.0, 20));
        engine.handle_pointer_event(event(InputEventType::PointerUp, PointerType::Pen, 460.0, 460.0, 21));
        let page = engine.document().get_page("page_001").unwrap();
        assert!(
            !page.strokes.iter().any(|stroke| stroke.tool_type == ToolType::Pen
                && stroke.points.first().is_some_and(|point| point.x == 400.0)),
            "[{interrupting_tool:?}] the next stroke must use the pushed tool, not Pen"
        );
    }
}

#[test]
fn a_style_change_during_a_stroke_applies_to_the_next_stroke() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    engine.set_style(StrokeStyle::pen("#111111", 4.0));

    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 0.0, 0.0, 1));
    engine.set_style(StrokeStyle::pen("#FF0000", 20.0));
    engine.handle_pointer_event(event(InputEventType::PointerUp, PointerType::Pen, 60.0, 10.0, 2));

    let page = engine.document().get_page("page_001").unwrap();
    let drawn = page.strokes.last().expect("stroke committed");
    assert_eq!(drawn.style.color, "#111111", "the stroke keeps its pen-down style");
    assert_eq!(drawn.style.width, 4.0);

    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 0.0, 200.0, 3));
    engine.handle_pointer_event(event(InputEventType::PointerUp, PointerType::Pen, 60.0, 210.0, 4));
    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.last().unwrap().style.color, "#FF0000");
}

#[test]
fn a_cancelled_stroke_is_named_in_the_packet() {
    // An empty packet is indistinguishable from "nothing happened", so the host
    // left the wet preview on screen as a ghost. Cancel still DISCARDS the
    // stroke; naming it is what lets the host un-draw it.
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);

    let preview = engine.handle_pointer_event(event(
        InputEventType::PointerDown,
        PointerType::Pen,
        10.0,
        10.0,
        1,
    ));
    let wet_id = preview.render_items[0].stroke_id.clone();
    engine.handle_pointer_event(event(InputEventType::PointerMove, PointerType::Pen, 40.0, 30.0, 2));

    let cancelled = engine.handle_pointer_event(event(
        InputEventType::PointerCancel,
        PointerType::Pen,
        40.0,
        30.0,
        3,
    ));
    assert_eq!(cancelled.discarded_stroke_ids, vec![wet_id]);
    assert!(
        cancelled.deleted_stroke_ids.is_empty(),
        "a cancelled stroke was never committed, so it is not a deletion"
    );
    assert!(
        !cancelled.dirty_regions.is_empty(),
        "the host needs the region to repaint"
    );
    assert!(
        engine.document().get_page("page_001").unwrap().strokes.is_empty(),
        "cancel discards the stroke"
    );

    // A cancel with nothing in flight still reports nothing.
    let idle = engine.handle_pointer_event(event(
        InputEventType::PointerCancel,
        PointerType::Pen,
        40.0,
        30.0,
        4,
    ));
    assert!(idle.discarded_stroke_ids.is_empty());
}

fn pointer_event(event_type: InputEventType, pointer_id: u64, x: f32, timestamp: u64) -> InputEvent {
    let mut event = event(event_type, PointerType::Pen, x, 20.0, timestamp);
    event.pointer_id = pointer_id;
    event
}

/// The Windows overlay's ids are offset from the browser's, so the two input
/// paths never share one.
const BROWSER: u64 = 1;
const NATIVE: u64 = 1_000_001;

#[test]
fn another_pointers_cancel_leaves_the_stroke_in_flight_alone() {
    // RC-7: the browser's pen-takeover cancel used to discard the NATIVE stroke,
    // whose own pen-up then got an empty packet — its ink lost.
    for terminal in [InputEventType::PointerCancel, InputEventType::PointerLeave] {
        let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
        engine.set_tool(ToolType::Pen);
        engine.handle_pointer_event(pointer_event(InputEventType::PointerDown, NATIVE, 0.0, 1));
        engine.handle_pointer_event(pointer_event(InputEventType::PointerMove, NATIVE, 50.0, 2));

        let foreign = engine.handle_pointer_event(pointer_event(terminal.clone(), BROWSER, 60.0, 3));
        assert!(
            foreign.discarded_stroke_ids.is_empty() && foreign.render_items.is_empty(),
            "[{terminal:?}] another pointer must not touch the stroke, got {foreign:?}"
        );

        engine.handle_pointer_event(pointer_event(InputEventType::PointerMove, NATIVE, 100.0, 4));
        let up = engine.handle_pointer_event(pointer_event(InputEventType::PointerUp, NATIVE, 150.0, 5));
        assert!(up.render_items.iter().any(|item| !item.is_preview), "the owner's up commits");
        let page = engine.document().get_page("page_001").unwrap();
        assert_eq!(page.strokes.len(), 1);
        assert_eq!(stroke_xs(&page.strokes[0]), vec![0.0, 50.0, 100.0, 150.0]);
    }
}

#[test]
fn another_pointers_up_and_move_cannot_commit_or_feed_the_stroke() {
    for tool in [ToolType::Pen, ToolType::Shape, ToolType::Lasso] {
        let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
        engine.set_tool(tool.clone());
        engine.handle_pointer_event(pointer_event(InputEventType::PointerDown, NATIVE, 0.0, 1));

        let moved = engine.handle_pointer_event(pointer_event(InputEventType::PointerMove, BROWSER, 500.0, 2));
        assert!(moved.render_items.is_empty(), "[{tool:?}] a foreign move must not feed the stroke");
        let up = engine.handle_pointer_event(pointer_event(InputEventType::PointerUp, BROWSER, 600.0, 3));
        assert!(
            up.render_items.is_empty()
                && up.discarded_stroke_ids.is_empty()
                && up.selected_stroke_ids.is_empty(),
            "[{tool:?}] a foreign up must not end the stroke, got {up:?}"
        );
        assert!(engine.document().get_page("page_001").unwrap().strokes.is_empty());

        engine.handle_pointer_event(pointer_event(InputEventType::PointerUp, NATIVE, 100.0, 4));
        if matches!(tool, ToolType::Lasso) {
            continue; // a lasso commits a selection, not a stroke
        }
        let page = engine.document().get_page("page_001").unwrap();
        assert_eq!(page.strokes.len(), 1, "[{tool:?}] the owner's up commits");
        assert!(
            page.strokes[0].points.iter().all(|point| point.x <= 100.0),
            "[{tool:?}] no foreign sample may reach the stroke"
        );
    }
}

#[test]
fn a_down_while_a_stroke_is_in_flight_discards_it_and_names_it() {
    // RC-A: a down used to overwrite the builder silently, so the host kept the
    // abandoned stroke's wet ink on screen with nothing telling it to drop it.
    // The new stroke wins — the overlay takes a browser stroke over this way.
    for second in [NATIVE, BROWSER] {
        let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
        engine.set_tool(ToolType::Pen);
        let first = engine.handle_pointer_event(pointer_event(InputEventType::PointerDown, BROWSER, 0.0, 1));
        let abandoned = first.render_items[0].stroke_id.clone();
        engine.handle_pointer_event(pointer_event(InputEventType::PointerMove, BROWSER, 50.0, 2));

        let down = engine.handle_pointer_event(pointer_event(InputEventType::PointerDown, second, 300.0, 3));
        assert_eq!(down.discarded_stroke_ids, vec![abandoned.clone()], "[{second}]");
        let wet = down
            .render_items
            .iter()
            .find(|item| item.is_preview)
            .expect("the new stroke's preview rides on the same packet");
        assert_ne!(wet.stroke_id, abandoned);

        // The old owner can no longer end anything; the new one commits.
        if second != BROWSER {
            let stale = engine.handle_pointer_event(pointer_event(InputEventType::PointerCancel, BROWSER, 60.0, 4));
            assert!(stale.discarded_stroke_ids.is_empty(), "[{second}] the takeover stroke survives");
        }
        engine.handle_pointer_event(pointer_event(InputEventType::PointerUp, second, 350.0, 5));
        let page = engine.document().get_page("page_001").unwrap();
        assert_eq!(page.strokes.len(), 1, "[{second}]");
        assert_eq!(stroke_xs(&page.strokes[0]), vec![300.0, 350.0], "[{second}]");
    }
}

#[test]
fn a_non_finite_coordinate_cannot_hang_the_engine() {
    // serde parses an out-of-range JSON literal such as 1e39 into f32::INFINITY
    // rather than failing, and an infinite segment end is one the ink path
    // resampler's fixed steps never reach — a freeze of every host thread
    // waiting on the engine mutex, including the one that closes the app.
    for tool in [ToolType::FountainPen, ToolType::Pen, ToolType::Highlighter] {
        let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
        engine.set_tool(tool.clone());

        let mut down = event(InputEventType::PointerDown, PointerType::Pen, 10.0, 10.0, 1);
        down.pressure = Some(0.2);
        engine.handle_pointer_event(down);
        let mut moved = event(InputEventType::PointerMove, PointerType::Pen, 20.0, 12.0, 2);
        moved.pressure = Some(0.7);
        engine.handle_pointer_event(moved);

        let mut up = event(InputEventType::PointerUp, PointerType::Pen, f32::INFINITY, 12.0, 3);
        up.pressure = Some(f32::NAN);
        let packet = engine.handle_pointer_event(up);

        let item = &packet.render_items[0];
        assert!(
            item.render_points
                .iter()
                .all(|point| point.x.is_finite() && point.y.is_finite() && point.width.is_finite()),
            "[{tool:?}] a non-finite coordinate must be clamped at the boundary"
        );
        assert!(item.bounding_box.width.is_finite() && item.bounding_box.height.is_finite());
        if let Some(path) = &item.path_d {
            assert!(
                !path.contains("NaN") && !path.contains("Infinity"),
                "[{tool:?}] emitted an undrawable path: {path}"
            );
        }
    }
}

#[test]
fn a_runaway_scale_stays_finite_and_erasable() {
    // scale_selection guards its arguments, and 20x is a legal drag. Applying
    // legal drags in a row overflowed f32 to infinity in 27 steps (hanging the
    // resampler), and blew the page spatial grid past 1e7 cells well before
    // that, so the next eraser tap never returned either.
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 100.0, 100.0, 1));
    engine.handle_pointer_event(event(InputEventType::PointerUp, PointerType::Pen, 300.0, 100.0, 2));
    let stroke_id = engine.document().get_page("page_001").unwrap().strokes[0]
        .stroke_id
        .clone();
    engine
        .document_mut()
        .get_page_mut("page_001")
        .unwrap()
        .selected_stroke_ids = vec![stroke_id];

    for step in 0..30 {
        engine.scale_selection("page_001", 0.0, 0.0, 20.0, 20.0, 10 + step);
    }
    let stroke = &engine.document().get_page("page_001").unwrap().strokes[0];
    assert!(
        stroke
            .points
            .iter()
            .all(|point| point.x.is_finite() && point.y.is_finite())
            && stroke.style.width.is_finite(),
        "a repeatedly scaled stroke must stay finite"
    );
    assert!(stroke.bounding_box.width.is_finite() && stroke.bounding_box.height.is_finite());

    // The query that used to never return: an eraser tap on a page holding a
    // stroke whose bounding box spans millions of grid cells.
    engine.clear_selection("page_001");
    engine.set_tool(ToolType::Eraser);
    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 5000.0, 5000.0, 100));
}

#[test]
fn a_pen_up_from_a_different_pointer_id_still_frees_touch_input() {
    // The Windows overlay can take the pen over mid-contact, and its pointer ids
    // are offset from the browser's — so the up that ends a contact may not
    // match the down that started it. Requiring a match left "a pen is down"
    // latched forever, and a latched pen rejects every touch as palm.
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 0.0, 0.0, 1));
    let mut up = event(InputEventType::PointerUp, PointerType::Pen, 10.0, 0.0, 2);
    up.pointer_id = 77;
    engine.handle_pointer_event(up);

    let mut touch = InputEvent::new(
        InputEventType::PointerDown,
        "document_001",
        "page_001",
        5,
        PointerType::Touch,
        50.0,
        50.0,
        5_000,
    );
    touch.allow_touch_drawing = true;
    let packet = engine.handle_pointer_event(touch);
    assert!(
        !packet.render_items.is_empty(),
        "touch must be accepted once the pen contact has ended"
    );
}

#[test]
fn an_abandoned_pen_contact_expires_instead_of_killing_touch_forever() {
    // Belt to the braces above: a down whose up is never delivered at all.
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 0.0, 0.0, 1_000));

    let touch_at = |timestamp: u64| {
        let mut touch = InputEvent::new(
            InputEventType::PointerDown,
            "document_001",
            "page_001",
            5,
            PointerType::Touch,
            50.0,
            50.0,
            timestamp,
        );
        touch.allow_touch_drawing = true;
        touch
    };

    let mut state = PointerState::default();
    state.update(&event(InputEventType::PointerDown, PointerType::Pen, 0.0, 0.0, 1_000));
    assert_eq!(
        TouchBlocker::classify(&touch_at(2_000), &state, 0),
        InputDisposition::Palm,
        "a pen that is genuinely down still blocks touch"
    );
    assert_eq!(
        TouchBlocker::classify(&touch_at(60_000), &state, 0),
        InputDisposition::Draw,
        "a contact with no events for a minute has been abandoned"
    );
}
