use super::*;

#[test]
fn eraser_splits_stroke_and_undo_restores_original() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        600,
        10.0,
        100.0,
        1,
    ));
    engine.send(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        600,
        80.0,
        100.0,
        2,
    ));
    engine.send(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        600,
        160.0,
        100.0,
        3,
    ));
    let original_packet = engine.send(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        600,
        240.0,
        100.0,
        4,
    ));
    let original_id = original_packet.render_items[0].stroke_id.clone();

    let erase_packet = engine.send(tool_event(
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
fn stroke_eraser_removes_whole_stroke_without_replacement_fragments() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        700,
        10.0,
        100.0,
        1,
    ));
    engine.send(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        700,
        160.0,
        100.0,
        2,
    ));
    let original_packet = engine.send(tool_event(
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
    let erase_packet = engine.send(erase);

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
    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        610,
        10.0,
        100.0,
        1,
    ));
    let original_packet = engine.send(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        610,
        110.0,
        100.0,
        2,
    ));
    let original_id = original_packet.render_items[0].stroke_id.clone();

    let erase_packet = engine.send(tool_event(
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
    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        612,
        10.0,
        100.0,
        1,
    ));
    engine.send(tool_event(
        InputEventType::PointerMove,
        ToolType::Pen,
        612,
        120.0,
        100.0,
        2,
    ));
    let original_packet = engine.send(tool_event(
        InputEventType::PointerUp,
        ToolType::Pen,
        612,
        240.0,
        100.0,
        3,
    ));
    let original_id = original_packet.render_items[0].stroke_id.clone();

    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::Eraser,
        613,
        80.0,
        100.0,
        4,
    ));
    let erase_packet = engine.send(tool_event(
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

// Parity guard for the native input overlay: it now carries the frontend's
// eraser sub-mode through OverlayRoute into `event.eraser_mode`. If that field
// is dropped (the old overlay bug), Stroke silently degrades to Partial. This
// asserts the two modes produce observably different packets, so the overlay's
// mode plumbing is meaningfully exercised at the engine boundary.
#[test]
fn stroke_eraser_deletes_entire_hit_stroke() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        620,
        10.0,
        100.0,
        1,
    ));
    let original_packet = engine.send(tool_event(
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
    let erase_packet = engine.send(erase_event);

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

/// Moving a selection rewrites stroke bounding boxes in place. The page's
/// spatial grid (already built here by an earlier eraser tap) must forget the
/// old positions, or the eraser keeps looking for the stroke where it was.
#[test]
fn eraser_finds_a_stroke_where_its_selection_was_moved_to() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    for (i, x) in [100.0f32, 120.0, 140.0].into_iter().enumerate() {
        let kind = match i {
            0 => InputEventType::PointerDown,
            2 => InputEventType::PointerUp,
            _ => InputEventType::PointerMove,
        };
        engine.send(tool_event(kind, ToolType::Pen, 1, x, 100.0, i as u64 + 1));
    }
    let id = engine.document().get_page("page_001").unwrap().strokes[0]
        .stroke_id
        .clone();
    let eraser_tap = |engine: &mut WritingEngine, x: f32, y: f32, ts: u64| {
        let mut down = tool_event(InputEventType::PointerDown, ToolType::Eraser, 2, x, y, ts);
        down.eraser_mode = EraserMode::Stroke;
        let packet = engine.send(down);
        let mut up = tool_event(InputEventType::PointerUp, ToolType::Eraser, 2, x, y, ts + 1);
        up.eraser_mode = EraserMode::Stroke;
        engine.send(up);
        packet
    };
    // Far from the stroke: erases nothing, but builds the grid.
    assert!(eraser_tap(&mut engine, 900.0, 1500.0, 10).deleted_stroke_ids.is_empty());

    engine.select_items("page_001", &[id.clone()]);
    engine.translate_selection("page_001", 600.0, 900.0, 20);
    engine.clear_selection("page_001");

    assert_eq!(eraser_tap(&mut engine, 720.0, 1000.0, 30).deleted_stroke_ids, vec![id]);
}

/// A width-1 eraser takes only the line it is on, and a fast swipe across many
/// lines leaves none between two of its samples.
#[test]
fn a_thin_eraser_takes_only_what_it_touches_and_skips_nothing() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    // Thin ink, so the eraser's own reach decides.
    engine.set_style(StrokeStyle::pen("#000000", 0.1));
    for index in 0..20u64 {
        let y = 100.0 + index as f32 * 1.37;
        engine.send(tool_event(InputEventType::PointerDown, ToolType::Pen, 700 + index, 10.0, y, 1));
        engine.send(tool_event(InputEventType::PointerUp, ToolType::Pen, 700 + index, 240.0, y, 2));
    }

    engine.set_tool(ToolType::Eraser);
    engine.set_style(StrokeStyle::pen("#FFFFFF", 1.0));
    let touch = engine.send(tool_event(InputEventType::PointerDown, ToolType::Eraser, 800, 40.0, 100.0, 3));
    assert_eq!(touch.deleted_stroke_ids.len(), 1, "the line 1.37 away stays");
    engine.send(tool_event(InputEventType::PointerUp, ToolType::Eraser, 800, 40.0, 100.0, 4));

    engine.send(tool_event(InputEventType::PointerDown, ToolType::Eraser, 801, 150.0, 90.0, 5));
    let swipe = engine.send(tool_event(InputEventType::PointerMove, ToolType::Eraser, 801, 150.0, 140.0, 6));
    assert_eq!(swipe.deleted_stroke_ids.len(), 20, "one hop crosses every line");
}
