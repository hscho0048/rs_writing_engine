use super::*;
use writing_engine::storage::page_data::PageData;

fn pen_stroke(id: &str, page_id: &str) -> Stroke {
    Stroke::new(
        id.to_string(),
        page_id.to_string(),
        ToolType::Pen,
        StrokeStyle::pen("#111111", 8.0),
        vec![
            StrokePoint::new(10.0, 20.0, 1),
            StrokePoint::new(90.0, 20.0, 2),
        ],
        1,
    )
}

fn page_ids(engine: &WritingEngine) -> Vec<String> {
    engine
        .document()
        .pages
        .iter()
        .map(|page| page.page_id.clone())
        .collect()
}

fn visible_page_ids(engine: &WritingEngine) -> Vec<String> {
    engine
        .document()
        .pages
        .iter()
        .filter(|page| !page.is_deleted)
        .map(|page| page.page_id.clone())
        .collect()
}

fn three_page_document() -> DocumentData {
    let mut document = DocumentData::new("document_001", "Page Editing", 720.0, 960.0);
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    document.pages.push(PageData::new("page_003", 720.0, 960.0));
    document
        .get_page_mut("page_002")
        .unwrap()
        .add_stroke(pen_stroke("stroke_0000000000000002", "page_002"));
    document
}

#[test]
fn cloned_as_deep_copies_content_under_a_new_identity() {
    let document = three_page_document();
    let source = document.get_page("page_002").unwrap();
    let copy = source.cloned_as("page_009");

    assert_eq!(copy.page_id, "page_009");
    assert_eq!(copy.strokes.len(), 1);
    assert_eq!(copy.strokes[0].page_id, "page_009", "strokes are re-stamped");
    assert_ne!(copy.strokes[0].stroke_id, source.strokes[0].stroke_id, "fresh stroke ids");
    assert_eq!(copy.strokes[0].points, source.strokes[0].points, "geometry is identical");
    assert_eq!((copy.width, copy.height), (source.width, source.height));
    assert!(copy.selected_stroke_ids.is_empty());
    assert!(!copy.is_deleted);
}

#[test]
fn add_page_is_undoable_and_redoable() {
    let mut engine = WritingEngine::from_document(three_page_document());
    assert!(!engine.can_undo());

    engine.add_page("page_004", 720.0, 960.0);
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003", "page_004"]);
    assert_eq!(engine.current_page_id(), "page_004");
    assert!(engine.can_undo(), "add_page must be recorded");

    engine.undo();
    assert_eq!(page_ids(&engine), vec!["page_001", "page_002", "page_003"], "undo removes the page entirely");
    assert_ne!(engine.current_page_id(), "page_004", "current page moves off the removed page");

    engine.redo();
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003", "page_004"]);
    assert_eq!(engine.current_page_id(), "page_004");
}

#[test]
fn soft_delete_is_undoable_and_redoable() {
    let mut engine = WritingEngine::from_document(three_page_document());

    assert_eq!(engine.soft_delete_pages(&["page_002".to_string()]), 1);
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_003"]);
    assert!(engine.can_undo(), "soft delete must be recorded");

    engine.undo();
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    assert_eq!(engine.document().pages[1].strokes.len(), 1, "content survives delete+undo");

    engine.redo();
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_003"]);
}

#[test]
fn restore_page_is_undoable_and_redo_never_replays_a_stale_delete() {
    let mut engine = WritingEngine::from_document(three_page_document());
    assert_eq!(engine.soft_delete_pages(&["page_003".to_string()]), 1);
    assert!(engine.restore_page("page_003"), "user restore button");
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"]);

    engine.undo(); // undoes the restore
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002"]);
    engine.undo(); // undoes the delete
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    engine.redo(); // delete again
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002"]);
    engine.redo(); // restore again
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    assert!(!engine.can_redo());
    assert!(!engine.restore_page("page_003"), "restoring a visible page is a no-op and records nothing");
    assert!(!engine.can_redo(), "a no-op restore must not clear redo either way");
}

#[test]
fn add_page_reviving_a_deleted_id_records_a_restore() {
    let mut engine = WritingEngine::from_document(three_page_document());
    assert_eq!(engine.soft_delete_pages(&["page_003".to_string()]), 1);
    engine.add_page("page_003", 720.0, 960.0); // legacy ensure path revives it
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    assert_eq!(page_ids(&engine).len(), 3, "revive keeps the physical page — no duplicate");

    engine.undo(); // undoes the revive
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002"]);
    assert_eq!(page_ids(&engine).len(), 3, "still physically present (soft)");
    engine.undo(); // undoes the delete
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    engine.redo();
    engine.redo();
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    assert_eq!(engine.document().get_page("page_002").unwrap().strokes.len(), 1, "unrelated content untouched");
}

#[test]
fn insert_page_after_lands_right_after_and_undoes() {
    let mut engine = WritingEngine::from_document(three_page_document());

    let packet = engine.insert_page_after(Some("page_001"), "page_004", 720.0, 960.0);
    assert!(packet.is_some());
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_004", "page_002", "page_003"]);
    assert_eq!(engine.current_page_id(), "page_004");

    engine.undo();
    assert_eq!(page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    engine.redo();
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_004", "page_002", "page_003"]);
}

#[test]
fn insert_page_after_none_goes_first_and_unknown_goes_last() {
    let mut engine = WritingEngine::from_document(three_page_document());
    assert!(engine.insert_page_after(None, "page_004", 720.0, 960.0).is_some());
    assert_eq!(visible_page_ids(&engine)[0], "page_004");
    assert!(engine.insert_page_after(Some("page_999"), "page_005", 720.0, 960.0).is_some());
    assert_eq!(visible_page_ids(&engine).last().unwrap(), "page_005");
    assert!(engine.insert_page_after(None, "page_005", 720.0, 960.0).is_none(), "duplicate id is refused");
}

#[test]
fn duplicate_page_copies_content_and_pdf_marker_and_undoes() {
    let mut document = three_page_document();
    {
        let page = document.get_page_mut("page_002").unwrap();
        page.template_id = Some("pdf".to_string());
        page.background = Some("pdf://src#page=2".to_string());
    }
    let mut engine = WritingEngine::from_document(document);

    assert!(engine.duplicate_page("page_002", "page_004").is_some());
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_004", "page_003"]);
    let copy = engine.document().get_page("page_004").unwrap();
    assert_eq!(copy.strokes.len(), 1);
    assert_eq!(copy.strokes[0].page_id, "page_004");
    assert_eq!(copy.background.as_deref(), Some("pdf://src#page=2"));
    assert_eq!(engine.current_page_id(), "page_004");

    engine.undo();
    assert_eq!(page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    engine.redo();
    let copy = engine.document().get_page("page_004").unwrap();
    assert_eq!(copy.strokes.len(), 1, "redo restores the duplicated content from the snapshot");
    assert!(engine.duplicate_page("page_999", "page_005").is_none());
}

#[test]
fn soft_delete_pages_is_one_undo_step() {
    let mut engine = WritingEngine::from_document(three_page_document());
    assert_eq!(engine.soft_delete_pages(&["page_001".to_string(), "page_003".to_string(), "page_999".to_string()]), 2);
    assert_eq!(visible_page_ids(&engine), vec!["page_002"]);
    engine.undo();
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"], "one undo restores both");
    assert_eq!(engine.soft_delete_pages(&[]), 0);
}

#[test]
fn rotate_page_swaps_size_maps_points_and_round_trips() {
    let mut engine = WritingEngine::from_document(three_page_document());
    let before = engine.document().get_page("page_002").unwrap().clone();
    assert_eq!((before.width, before.height), (720.0, 960.0));

    assert!(engine.rotate_page("page_002", true).is_some());
    let page = engine.document().get_page("page_002").unwrap();
    assert_eq!((page.width, page.height), (960.0, 720.0));
    assert_eq!(page.rotation, 90.0);
    // (10,20) on a 960-tall page → (960-20, 10) = (940, 10)
    let p = &page.strokes[0].points[0];
    assert!((p.x - 940.0).abs() < 1e-3 && (p.y - 10.0).abs() < 1e-3, "point rotated CW: {p:?}");
    assert!(page.strokes[0].bounding_box.x > 800.0, "bounding box was recomputed");
    assert!(engine.can_undo());

    engine.undo();
    let page = engine.document().get_page("page_002").unwrap();
    assert_eq!((page.width, page.height), (720.0, 960.0));
    assert_eq!(page.rotation, 0.0);
    let p = &page.strokes[0].points[0];
    assert!((p.x - 10.0).abs() < 1e-3 && (p.y - 20.0).abs() < 1e-3, "undo restores the point: {p:?}");

    engine.redo();
    assert_eq!(engine.document().get_page("page_002").unwrap().rotation, 90.0);
    for _ in 0..3 { engine.rotate_page("page_002", true); }
    let page = engine.document().get_page("page_002").unwrap();
    assert_eq!(page.rotation, 0.0, "four turns return to 0");
    let p = &page.strokes[0].points[0];
    assert!((p.x - 10.0).abs() < 1e-3 && (p.y - 20.0).abs() < 1e-3);
    assert!(engine.rotate_page("page_999", true).is_none());
}

#[test]
fn rotate_page_counter_clockwise_maps_points_and_undoes() {
    let mut engine = WritingEngine::from_document(three_page_document());
    assert!(engine.rotate_page("page_002", false).is_some());
    let page = engine.document().get_page("page_002").unwrap();
    assert_eq!((page.width, page.height), (960.0, 720.0));
    assert_eq!(page.rotation, 270.0);
    // CCW on a 720-wide page: (x, y) → (y, W − x); (10, 20) → (20, 710)
    let p = &page.strokes[0].points[0];
    assert!((p.x - 20.0).abs() < 1e-3 && (p.y - 710.0).abs() < 1e-3, "point rotated CCW: {p:?}");

    engine.undo();
    let page = engine.document().get_page("page_002").unwrap();
    assert_eq!((page.width, page.height, page.rotation), (720.0, 960.0, 0.0));
    let p = &page.strokes[0].points[0];
    assert!((p.x - 10.0).abs() < 1e-3 && (p.y - 20.0).abs() < 1e-3);

    engine.redo();
    assert_eq!(engine.document().get_page("page_002").unwrap().rotation, 270.0);
    // CW after CCW is the identity.
    assert!(engine.rotate_page("page_002", true).is_some());
    let page = engine.document().get_page("page_002").unwrap();
    assert_eq!((page.width, page.height, page.rotation), (720.0, 960.0, 0.0));
}

#[test]
fn rotate_page_turns_typed_text_glyphs_with_the_page() {
    // A text anchor's points hold only its position, so nothing in the point
    // remap tells the host to turn the glyphs — `text_rotation` does.
    let mut document = three_page_document();
    let mut text = Stroke::new(
        "stroke_0000000000000009".to_string(),
        "page_002".to_string(),
        ToolType::Text,
        StrokeStyle::pen("#222222", 16.0),
        vec![StrokePoint::new(30.0, 40.0, 1)],
        1,
    );
    text.text = Some("hello".to_string());
    document
        .get_page_mut("page_002")
        .unwrap()
        .add_stroke(text);
    let mut engine = WritingEngine::from_document(document);

    let text_rotation = |engine: &WritingEngine| {
        engine
            .document()
            .get_page("page_002")
            .unwrap()
            .strokes
            .iter()
            .find(|stroke| stroke.tool_type == ToolType::Text)
            .expect("text stroke is still there")
            .text_rotation
    };

    let packet = engine.rotate_page("page_002", true).expect("rotate");
    assert_eq!(text_rotation(&engine), 90.0);
    let item = packet
        .render_items
        .iter()
        .find(|item| item.tool_type == ToolType::Text)
        .expect("the packet carries the text item");
    assert_eq!(item.text_rotation, 90.0, "the host is told to turn the glyphs");
    // The pen stroke on the same page rotates through its points alone.
    let pen = packet
        .render_items
        .iter()
        .find(|item| item.tool_type == ToolType::Pen)
        .expect("the packet carries the pen item");
    assert_eq!(pen.text_rotation, 0.0);

    engine.undo();
    assert_eq!(text_rotation(&engine), 0.0, "undo turns the glyphs back");

    engine.redo();
    for _ in 0..3 {
        engine.rotate_page("page_002", true);
    }
    assert_eq!(text_rotation(&engine), 0.0, "four turns return to 0");
}
