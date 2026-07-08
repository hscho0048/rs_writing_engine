use super::*;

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

// Parity guard for the native input overlay: it now carries the frontend's
// eraser sub-mode through OverlayRoute into `event.eraser_mode`. If that field
// is dropped (the old overlay bug), Stroke silently degrades to Partial. This
// asserts the two modes produce observably different packets, so the overlay's
// mode plumbing is meaningfully exercised at the engine boundary.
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
