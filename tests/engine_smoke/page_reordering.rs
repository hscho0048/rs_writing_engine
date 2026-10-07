use super::*;

// A per-page stroke must ride along with the page when it is reordered ??content is
// keyed by page identity, not by slot.
fn pen_stroke(id: &str, page_id: &str) -> Stroke {
    Stroke::new(
        id.to_string(),
        page_id.to_string(),
        ToolType::Pen,
        StrokeStyle::pen("#111111", 8.0),
        vec![
            StrokePoint::new(10.0, 10.0, 1),
            StrokePoint::new(90.0, 10.0, 2),
        ],
        1,
    )
}

#[test]
fn reorder_first_page_to_last_carries_content_and_keeps_selection() {
    use writing_engine::storage::page_data::PageData;

    let mut document = DocumentData::new("document_001", "Reorder Test", 720.0, 960.0);
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    document.pages.push(PageData::new("page_003", 720.0, 960.0));
    document
        .get_page_mut("page_001")
        .unwrap()
        .add_stroke(pen_stroke("stroke_0000000000000001", "page_001"));

    let mut engine = WritingEngine::from_document(document);
    let current_before = engine.current_page_id().to_string();

    assert!(engine.reorder_page("page_001", 2));

    let ids: Vec<&str> = engine
        .document()
        .pages
        .iter()
        .map(|page| page.page_id.as_str())
        .collect();
    assert_eq!(ids, vec!["page_002", "page_003", "page_001"]);
    // The moved page kept its stroke (content rode along with the page).
    assert!(!engine.document().pages[2].strokes.is_empty());
    // Current selection is identity-stable across a reorder.
    assert_eq!(engine.current_page_id(), current_before);
}

#[test]
fn reorder_last_page_to_first_carries_content() {
    use writing_engine::storage::page_data::PageData;

    let mut document = DocumentData::new("document_001", "Reorder Test", 720.0, 960.0);
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    document.pages.push(PageData::new("page_003", 720.0, 960.0));
    document
        .get_page_mut("page_003")
        .unwrap()
        .add_stroke(pen_stroke("stroke_0000000000000003", "page_003"));

    let mut engine = WritingEngine::from_document(document);
    assert!(engine.reorder_page("page_003", 0));

    let ids: Vec<&str> = engine
        .document()
        .pages
        .iter()
        .map(|page| page.page_id.as_str())
        .collect();
    assert_eq!(ids, vec!["page_003", "page_001", "page_002"]);
    assert!(!engine.document().pages[0].strokes.is_empty());
}

#[test]
fn reorder_page_rejects_unknown_or_deleted_and_leaves_order() {
    use writing_engine::storage::page_data::PageData;

    let mut document = DocumentData::new("document_001", "Reorder Test", 720.0, 960.0);
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    let mut engine = WritingEngine::from_document(document);

    assert!(!engine.reorder_page("page_999", 0), "unknown id is a no-op");
    assert_eq!(engine.soft_delete_pages(&["page_002".to_string()]), 1);
    assert!(
        !engine.reorder_page("page_002", 0),
        "a soft-deleted page cannot be reordered"
    );
    let ids: Vec<&str> = engine
        .document()
        .pages
        .iter()
        .map(|page| page.page_id.as_str())
        .collect();
    assert_eq!(ids, vec!["page_001", "page_002"]);
}

// PDF-backed pages carry their `pdf://src#page=N` source marker through a reorder ??// the invariant that lets PDF page reorder stay background-correct (the frontend now
// renders each page by its marker-derived source_page, not by slot).
#[test]
fn reorder_pdf_backed_pages_carries_source_markers() {
    use writing_engine::storage::page_data::PageData;

    let mut document = DocumentData::new("document_001", "PDF Reorder", 612.0, 792.0);
    document.pages.clear();
    for number in 1..=3 {
        let mut page = PageData::new(format!("page_{number:03}"), 612.0, 792.0);
        page.template_id = Some("pdf".to_string());
        page.background = Some(format!("pdf://src#page={number}"));
        document.pages.push(page);
    }
    let mut engine = WritingEngine::from_document(document);

    // Move the first PDF page (source #page=1) to the last visible slot.
    assert!(engine.reorder_page("page_001", 2));

    let markers: Vec<Option<&str>> = engine
        .document()
        .pages
        .iter()
        .map(|page| page.background.as_deref())
        .collect();
    assert_eq!(
        markers,
        vec![
            Some("pdf://src#page=2"),
            Some("pdf://src#page=3"),
            Some("pdf://src#page=1"),
        ],
        "each page's source-page marker must ride with the page across reorder"
    );
    let ids: Vec<&str> = engine
        .document()
        .pages
        .iter()
        .map(|page| page.page_id.as_str())
        .collect();
    assert_eq!(ids, vec!["page_002", "page_003", "page_001"]);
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

#[test]
fn reorder_then_undo_restores_order_and_content() {
    use writing_engine::storage::page_data::PageData;

    let mut document = DocumentData::new("document_001", "Undo Reorder", 720.0, 960.0);
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    document.pages.push(PageData::new("page_003", 720.0, 960.0));
    document
        .get_page_mut("page_001")
        .unwrap()
        .add_stroke(pen_stroke("stroke_0000000000000001", "page_001"));
    let mut engine = WritingEngine::from_document(document);
    let current_before = engine.current_page_id().to_string();
    assert!(!engine.can_undo());

    assert!(engine.reorder_page("page_001", 2));
    assert!(engine.can_undo(), "a reorder must be recorded as undoable");
    assert_eq!(page_ids(&engine), vec!["page_002", "page_003", "page_001"]);

    engine.undo();
    assert_eq!(
        page_ids(&engine),
        vec!["page_001", "page_002", "page_003"],
        "undo restores order"
    );
    assert!(
        !engine.document().pages[0].strokes.is_empty(),
        "the moved page keeps its stroke"
    );
    assert_eq!(
        engine.current_page_id(),
        current_before,
        "current page is identity-stable"
    );
    assert!(engine.can_redo());
}

#[test]
fn reorder_redo_reapplies() {
    use writing_engine::storage::page_data::PageData;

    let mut document = DocumentData::new("document_001", "Undo Reorder", 720.0, 960.0);
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    document.pages.push(PageData::new("page_003", 720.0, 960.0));
    document
        .get_page_mut("page_001")
        .unwrap()
        .add_stroke(pen_stroke("stroke_0000000000000001", "page_001"));
    let mut engine = WritingEngine::from_document(document);

    engine.reorder_page("page_001", 2);
    engine.undo();
    engine.redo();
    assert_eq!(
        page_ids(&engine),
        vec!["page_002", "page_003", "page_001"],
        "redo reapplies the reorder"
    );
    assert!(!engine.document().pages[2].strokes.is_empty());
}

#[test]
fn reorder_undo_with_interleaved_soft_deleted_page() {
    use writing_engine::storage::page_data::PageData;

    // Physical [page_001, page_x, page_002, page_003] with page_x soft-deleted;
    // visible order is [page_001, page_002, page_003].
    let mut document = DocumentData::new("document_001", "Undo Reorder", 720.0, 960.0);
    document.pages.push(PageData::new("page_x", 720.0, 960.0));
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    document.pages.push(PageData::new("page_003", 720.0, 960.0));
    let mut engine = WritingEngine::from_document(document);
    assert_eq!(engine.soft_delete_pages(&["page_x".to_string()]), 1);

    assert!(engine.reorder_page("page_001", 2));
    assert_eq!(
        visible_page_ids(&engine),
        vec!["page_002", "page_003", "page_001"]
    );

    engine.undo();
    assert_eq!(
        visible_page_ids(&engine),
        vec!["page_001", "page_002", "page_003"],
        "undo restores the exact visible order"
    );
    assert!(
        engine
            .document()
            .pages
            .iter()
            .find(|p| p.page_id == "page_x")
            .unwrap()
            .is_deleted,
        "the interleaved soft-deleted page stays deleted"
    );
}

#[test]
fn reorder_noop_does_not_record() {
    use writing_engine::storage::page_data::PageData;

    let mut document = DocumentData::new("document_001", "Undo Reorder", 720.0, 960.0);
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    let mut engine = WritingEngine::from_document(document);

    // Moving a page to its own current visible index is a no-op: it must succeed but
    // must NOT push a dead undo entry (which would also wipe the redo stack).
    assert!(engine.reorder_page("page_001", 0));
    assert!(
        !engine.can_undo(),
        "a no-op reorder must not create an undo entry"
    );
}
