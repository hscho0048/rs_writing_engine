use super::*;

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
fn copy_selection_returns_selected_strokes_without_recording_history() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let packet = {
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerDown,
            ToolType::Pen,
            781,
            100.0,
            100.0,
            1,
        ));
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerUp,
            ToolType::Pen,
            781,
            160.0,
            120.0,
            2,
        ))
    };
    let stroke_id = packet.render_items[0].stroke_id.clone();
    engine.undo();
    engine.redo();
    engine
        .document_mut()
        .get_page_mut("page_001")
        .unwrap()
        .selected_stroke_ids = vec![stroke_id.clone()];

    let copied = engine.copy_selection("page_001");

    assert_eq!(copied.len(), 1);
    assert_eq!(copied[0].stroke_id, stroke_id);
    assert!(!engine.can_redo(), "copy must not create an undo entry");
}

#[test]
fn paste_strokes_assigns_new_ids_offsets_and_selects_pasted_strokes() {
    let mut source = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let packet = {
        source.handle_pointer_event(tool_event(
            InputEventType::PointerDown,
            ToolType::Pen,
            782,
            100.0,
            100.0,
            1,
        ));
        source.handle_pointer_event(tool_event(
            InputEventType::PointerUp,
            ToolType::Pen,
            782,
            160.0,
            120.0,
            2,
        ))
    };
    let original_id = packet.render_items[0].stroke_id.clone();
    source
        .document_mut()
        .get_page_mut("page_001")
        .unwrap()
        .selected_stroke_ids = vec![original_id.clone()];
    let copied = source.copy_selection("page_001");

    let mut target = WritingEngine::new("document_002", "Second Notebook", 1080.0, 1920.0);
    let paste_packet = target.paste_strokes("page_001", &copied, 24.0, 24.0, 10);

    assert_eq!(paste_packet.render_items.len(), 1);
    let page = target.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
    let pasted = &page.strokes[0];
    assert_ne!(pasted.stroke_id, original_id);
    assert_eq!(pasted.page_id, "page_001");
    assert!((pasted.points[0].x - 124.0).abs() < 0.01);
    assert!((pasted.points[0].y - 124.0).abs() < 0.01);
    assert_eq!(page.selected_stroke_ids, vec![pasted.stroke_id.clone()]);
    assert_eq!(
        paste_packet.selected_stroke_ids,
        vec![pasted.stroke_id.clone()]
    );

    target.undo();
    let page = target.document().get_page("page_001").unwrap();
    assert!(page.strokes.is_empty());
    assert!(page.selected_stroke_ids.is_empty());
}

#[test]
fn delete_selection_removes_selected_strokes_and_restores_them_on_undo() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    let first_packet = {
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerDown,
            ToolType::Pen,
            783,
            100.0,
            100.0,
            1,
        ));
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerUp,
            ToolType::Pen,
            783,
            160.0,
            120.0,
            2,
        ))
    };
    let second_packet = {
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerDown,
            ToolType::Pen,
            784,
            300.0,
            300.0,
            3,
        ));
        engine.handle_pointer_event(tool_event(
            InputEventType::PointerUp,
            ToolType::Pen,
            784,
            360.0,
            320.0,
            4,
        ))
    };
    let first_id = first_packet.render_items[0].stroke_id.clone();
    let second_id = second_packet.render_items[0].stroke_id.clone();
    engine
        .document_mut()
        .get_page_mut("page_001")
        .unwrap()
        .selected_stroke_ids = vec![first_id.clone()];

    let delete_packet = engine.delete_selection("page_001", 10);

    assert_eq!(delete_packet.deleted_stroke_ids, vec![first_id.clone()]);
    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
    assert_eq!(page.strokes[0].stroke_id, second_id);
    assert!(page.selected_stroke_ids.is_empty());

    engine.undo();
    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 2);
    assert_eq!(page.strokes[0].stroke_id, first_id);
    assert_eq!(page.strokes[1].stroke_id, second_id);
}

pub(super) fn draw_lasso(engine: &mut WritingEngine) -> writing_engine::RenderPacket {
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
