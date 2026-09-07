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
}

#[test]
fn soft_delete_is_undoable_and_redoable() {
    let mut engine = WritingEngine::from_document(three_page_document());

    assert!(engine.soft_delete_page("page_002"));
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_003"]);
    assert!(engine.can_undo(), "soft delete must be recorded");

    engine.undo();
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    assert_eq!(engine.document().pages[1].strokes.len(), 1, "content survives delete+undo");

    engine.redo();
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_003"]);
}

#[test]
fn add_page_that_revives_a_deleted_id_records_nothing_new() {
    let mut engine = WritingEngine::from_document(three_page_document());
    engine.soft_delete_page("page_003");
    engine.undo(); // history: empty
    assert!(!engine.can_undo());
    engine.soft_delete_page("page_003");
    // Reviving through add_page is the legacy `ensure` path — it must not push an
    // AddPage whose undo would hard-remove a page that had content.
    engine.add_page("page_003", 720.0, 960.0);
    assert_eq!(visible_page_ids(&engine), vec!["page_001", "page_002", "page_003"]);
    engine.undo(); // undoes the soft delete, not an AddPage
    assert_eq!(page_ids(&engine).len(), 3);
}
