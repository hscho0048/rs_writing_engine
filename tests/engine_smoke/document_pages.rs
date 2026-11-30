use super::*;
use writing_engine::search::handwriting_index::HandwritingIndexEntry;

/// A note whose first page holds pen strokes with these ids: OCR lines are only
/// searchable while the strokes they name are still on the page.
fn inked_document(stroke_ids: &[&str]) -> DocumentData {
    let mut document = DocumentData::new("document_001", "Notebook", 1080.0, 1920.0);
    let page = document.get_page_mut("page_001").unwrap();
    for id in stroke_ids {
        page.add_stroke(Stroke::new(
            id.to_string(),
            "page_001".to_string(),
            ToolType::Pen,
            StrokeStyle::pen("#000000", 2.0),
            vec![StrokePoint::new(20.0, 20.0, 1), StrokePoint::new(120.0, 20.0, 2)],
            1,
        ));
    }
    document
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
    engine.send(tool_event(
        InputEventType::PointerDown,
        ToolType::Pen,
        909,
        30.0,
        80.0,
        10,
    ));
    let packet = engine.send(tool_event(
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
    let mut engine = WritingEngine::from_document(inked_document(&["stroke_001"]));
    engine.apply_ocr_result(OcrResult {
        page_id: "page_001".to_string(),
        block_id: "block_001".to_string(),
        text: "Rust writing engine search".to_string(),
        confidence: 0.92,
        bbox: Rect::new(10.0, 20.0, 200.0, 30.0),
        stroke_ids: vec!["stroke_001".to_string()],
    });

    let results = engine.search_handwriting_with_query(writing_engine::SearchQuery::new("writing"));

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].page_id, "page_001");
    assert_eq!(results[0].bbox, Rect::new(10.0, 20.0, 200.0, 30.0));
    assert_eq!(results[0].match_ranges[0].start, 5);
}

#[test]
fn ocr_results_survive_a_save_and_load_round_trip() {
    let mut engine = WritingEngine::from_document(inked_document(&["stroke_001", "stroke_002"]));
    engine.apply_ocr_results(vec![
        OcrResult {
            page_id: "page_001".to_string(),
            block_id: "local_ai_line_0".to_string(),
            text: "handwritten first line".to_string(),
            confidence: 0.81,
            bbox: Rect::new(10.0, 20.0, 200.0, 30.0),
            stroke_ids: vec!["stroke_001".to_string()],
        },
        OcrResult {
            page_id: "page_001".to_string(),
            block_id: "local_ai_line_1".to_string(),
            text: "corrected second line".to_string(),
            confidence: 1.0,
            bbox: Rect::new(10.0, 60.0, 200.0, 30.0),
            stroke_ids: vec!["stroke_002".to_string()],
        },
    ]);

    let json = engine.save_document_json().expect("document should serialize");
    let reloaded = WritingEngine::load_document_json(&json).expect("document should load");

    let entries = &reloaded.search_index().entries;
    assert_eq!(entries.len(), 2, "both OCR blocks must come back");
    let corrected = entries
        .iter()
        .find(|entry| entry.block_id == "local_ai_line_1")
        .expect("the corrected line must survive the round trip");
    assert_eq!(corrected.text, "corrected second line");
    assert_eq!(corrected.confidence, 1.0);
    assert_eq!(corrected.stroke_ids, vec!["stroke_002".to_string()]);
    assert_eq!(corrected.bbox, Rect::new(10.0, 60.0, 200.0, 30.0));
    assert_eq!(reloaded.search_handwriting_with_query(writing_engine::SearchQuery::new("corrected")).len(), 1);
}

#[test]
fn documents_saved_before_search_blocks_still_load() {
    // A pre-change document file: no `search_blocks` key at all. It must load with
    // an empty index instead of failing, which is exactly the old behavior.
    let legacy = r#"{
        "document_id": "document_001",
        "title": "Notebook",
        "pages": [],
        "created_at": 0,
        "updated_at": 0,
        "storage_version": "1.0.0",
        "source_pdf_id": null
    }"#;

    let engine = WritingEngine::load_document_json(legacy).expect("legacy document should load");

    assert!(engine.search_index().entries.is_empty());
    assert!(engine.document().search_blocks.is_empty());
}

#[test]
fn pdf_text_is_derived_from_the_page_and_never_persisted() {
    // `pdf_text` entries are re-seeded from `page.pdf_text` on every load, so saving
    // them would store the text twice and let the stale copy shadow a later edit.
    let mut document = inked_document(&["stroke_001"]);
    document.get_page_mut("page_001").unwrap().pdf_text =
        Some("imported pdf paragraph".to_string());

    let mut engine = WritingEngine::from_document(document);
    engine.apply_ocr_result(OcrResult {
        page_id: "page_001".to_string(),
        block_id: "local_ai_line_0".to_string(),
        text: "handwritten note".to_string(),
        confidence: 0.9,
        bbox: Rect::new(10.0, 20.0, 200.0, 30.0),
        stroke_ids: vec!["stroke_001".to_string()],
    });

    assert_eq!(engine.search_handwriting_with_query(writing_engine::SearchQuery::new("paragraph")).len(), 1);
    let saved: Vec<&str> = engine
        .document()
        .search_blocks
        .iter()
        .map(|block| block.block_id.as_str())
        .collect();
    assert_eq!(
        saved,
        vec!["local_ai_line_0"],
        "only real OCR blocks may reach disk"
    );

    let json = engine.save_document_json().expect("document should serialize");
    let reloaded = WritingEngine::load_document_json(&json).expect("document should load");

    assert_eq!(reloaded.search_index().entries.len(), 2);
    assert_eq!(
        reloaded.search_handwriting_with_query(writing_engine::SearchQuery::new("paragraph")).len(),
        1,
        "the PDF text is re-derived on load, exactly once"
    );
    assert_eq!(reloaded.search_handwriting_with_query(writing_engine::SearchQuery::new("handwritten")).len(), 1);
}

#[test]
fn legacy_persisted_pdf_text_blocks_do_not_double_index_on_load() {
    // Builds before the mirror learned to skip derived entries wrote `pdf_text`
    // blocks into `search_blocks`. Loading such a document must index the page once,
    // let the freshly derived text win over the stored copy, and drop the stale
    // block so the next save is clean.
    let mut document = inked_document(&["stroke_001"]);
    document.get_page_mut("page_001").unwrap().pdf_text = Some("current pdf text".to_string());
    document.search_blocks = vec![
        HandwritingIndexEntry {
            page_id: "page_001".to_string(),
            block_id: "pdf_text".to_string(),
            text: "stale pdf text".to_string(),
            confidence: 1.0,
            bbox: Rect::new(0.0, 0.0, 1080.0, 1920.0),
            stroke_ids: Vec::new(),
            folded: Default::default(),
        },
        HandwritingIndexEntry {
            page_id: "page_001".to_string(),
            block_id: "local_ai_line_0".to_string(),
            text: "handwritten note".to_string(),
            confidence: 0.9,
            bbox: Rect::new(10.0, 20.0, 200.0, 30.0),
            stroke_ids: vec!["stroke_001".to_string()],
            folded: Default::default(),
        },
    ];

    let engine = WritingEngine::from_document(document);

    assert_eq!(engine.search_index().entries.len(), 2);
    let pdf_hits = engine.search_handwriting_with_query(writing_engine::SearchQuery::new("pdf text"));
    assert_eq!(pdf_hits.len(), 1, "the page must be indexed once, not twice");
    assert_eq!(
        pdf_hits[0].text, "current pdf text",
        "the derived text must win over the persisted copy"
    );
    assert_eq!(engine.search_handwriting_with_query(writing_engine::SearchQuery::new("handwritten")).len(), 1);
    assert!(
        engine
            .document()
            .search_blocks
            .iter()
            .all(|block| block.block_id != "pdf_text"),
        "re-saving a legacy document must drop its persisted pdf_text blocks"
    );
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
            .engine_mut(document_id)
            .unwrap()
            .apply_ocr_result(OcrResult {
                page_id: "page_001".to_string(),
                block_id: format!("{document_id}_block"),
                text: format!("{document_id} shared search text"),
                confidence: 0.9,
                bbox: Rect::new(10.0, 10.0, 100.0, 20.0),
                stroke_ids: Vec::new(),
            });
    }

    let results = workspace.search_all_documents(writing_engine::SearchQuery::new("shared"));

    assert_eq!(results.len(), 2);
    assert!(results.iter().any(|result| result.document_id == "doc_a"));
    assert!(results.iter().any(|result| result.document_id == "doc_b"));
}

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
        engine.render_page("page_001");
    }
    assert!(
        !engine.can_undo(),
        "rendering must not record any undoable operation"
    );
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

#[test]
fn document_persistence_is_independent_of_operation_log() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    // Draw a stroke: this persists content in the document.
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

    assert_eq!(engine.soft_delete_pages(&["page_002".to_string()]), 1);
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

#[test]
fn search_index_for_document_matches_the_engines_index() {
    use writing_engine::search::search_index::SearchQuery;
    let mut engine = WritingEngine::new("document_s", "Notebook", 720.0, 960.0);
    engine.apply_ocr_result(OcrResult {
        page_id: "page_001".to_string(),
        block_id: "b1".to_string(),
        text: "Ink İstanbul notes".to_string(),
        confidence: 0.9,
        bbox: Rect::new(0.0, 0.0, 10.0, 10.0),
        stroke_ids: vec![],
    });
    let json = engine.save_document_json().unwrap();
    let mut document: DocumentData = serde_json::from_str(&json).unwrap();
    document.get_page_mut("page_001").unwrap().pdf_text = Some("printed Ink text".to_string());
    let reopened = WritingEngine::from_document(document.clone());
    let standalone = WritingEngine::search_index_for_document(&document);
    assert_eq!(&standalone, reopened.search_index());
    for text in ["ink", "INK", "istanbul", "İst", "notes"] {
        let query = SearchQuery::new(text);
        assert_eq!(
            standalone.search(&query),
            reopened.search_handwriting_with_query(query.clone())
        );
    }
}

#[test]
fn folded_text_is_not_serialized_and_keeps_char_ranges() {
    use writing_engine::search::search_index::{SearchIndex, SearchQuery};
    let json = r#"{"page_id":"p","block_id":"b","text":"AİB ink","confidence":1.0,"bbox":{"x":0.0,"y":0.0,"width":1.0,"height":1.0},"stroke_ids":[]}"#;
    let entry: HandwritingIndexEntry = serde_json::from_str(json).unwrap();
    let index = SearchIndex { entries: vec![entry.clone()] };
    let results = index.search(&SearchQuery::new("ink"));
    // "AİB ink": İ is one char, so "ink" starts at char 4 — char indices, not bytes.
    assert_eq!((results[0].match_ranges[0].start, results[0].match_ranges[0].end), (4, 7));
    // A second query reuses the folded text and answers the same.
    assert_eq!(index.search(&SearchQuery::new("INK")), results);
    let back = serde_json::to_string(&index.entries[0]).unwrap();
    assert!(!back.contains("folded"));
    assert_eq!(index.entries[0], entry);
}

/// Plan §10.2 #3: PDF text stored garbled by an earlier build is dropped on
/// load — not indexed, not summarized, and the page reads as unread again.
#[test]
fn garbled_stored_pdf_text_is_dropped_on_load() {
    let mut document = DocumentData::new("document_001", "Notebook", 1080.0, 1920.0);
    document.get_page_mut("page_001").unwrap().pdf_text = Some("< \u{12}".to_string());
    let engine = WritingEngine::from_document(document);
    assert_eq!(engine.document().pages[0].pdf_text, None);
    assert!(engine.search_index().entries.is_empty());
}

/// A note imported from a PDF: pages 1 and 2 show source pages 1 and 2, page 3
/// is one the user added. Text as an older reader (1) stored it.
fn pdf_note_read_by_reader_1() -> DocumentData {
    let mut document = DocumentData::new("document_001", "Notebook", 1080.0, 1920.0);
    document.source_pdf_id = Some("pdf_1".to_string());
    document.pdf_text_reader = 1;
    document.pages[0].background = Some("pdf://pdf_1#page=1".to_string());
    document.pages[0].pdf_text = Some("Tellmealittlebit 면 접".to_string());
    document.ensure_page("page_002", 1080.0, 1920.0).background = Some("pdf://pdf_1#page=2".to_string());
    document.pages[1].pdf_text = Some(String::new());
    document.ensure_page("page_003", 1080.0, 1920.0);
    document
}

/// Plan §11.11 (2): opening a note an older reader read changes nothing — its
/// old text stays searchable until the pages are read again.
#[test]
fn an_older_readers_note_is_untouched_on_open() {
    let document = pdf_note_read_by_reader_1();
    let engine = WritingEngine::from_document(document.clone());
    assert_eq!(serde_json::to_string(engine.document()).unwrap(), serde_json::to_string(&document).unwrap());
    assert_eq!(engine.search_handwriting_with_query(writing_engine::SearchQuery::new("tellme")).len(), 1);
}

/// Every source page is read again under an older reader; under the current
/// one only pages never read are. Pages the user added never are.
#[test]
fn pdf_pages_to_read_follow_the_reader() {
    use writing_engine::storage::document_data::PDF_TEXT_READER;
    let mut document = pdf_note_read_by_reader_1();
    assert_eq!(document.pdf_pages_to_read(), vec![1, 2]);
    document.pdf_text_reader = PDF_TEXT_READER;
    assert!(document.pdf_pages_to_read().is_empty(), "both pages read by this reader");
    document.pages[1].pdf_text = None;
    assert_eq!(document.pdf_pages_to_read(), vec![2]);
    assert!(DocumentData::new("d", "plain", 10.0, 10.0).pdf_pages_to_read().is_empty());
}

/// The frontend's text replaces what an older reader stored — an emptied page
/// drops its old index entry — and the note is stamped once every page to read
/// is in. Nothing is left to read after that.
#[test]
fn stored_pdf_text_replaces_an_older_readers_text_and_stamps_the_note() {
    use std::collections::HashMap;
    use writing_engine::storage::document_data::PDF_TEXT_READER;
    let mut engine = WritingEngine::from_document(pdf_note_read_by_reader_1());
    let texts = HashMap::from([(1, " Tell me a little bit\n면접 ".to_string()), (2, String::new())]);
    let results = engine.document_mut().store_pdf_text(&texts);
    engine.apply_ocr_results(results);

    let document = engine.document();
    assert_eq!(document.pages[0].pdf_text.as_deref(), Some("Tell me a little bit\n면접"));
    assert_eq!(document.pages[1].pdf_text.as_deref(), Some(""));
    assert_eq!(document.pages[2].pdf_text, None, "a page the user added is not PDF text");
    assert_eq!(document.pdf_text_reader, PDF_TEXT_READER);
    assert!(document.pdf_pages_to_read().is_empty());
    assert!(engine.search_handwriting_with_query(writing_engine::SearchQuery::new("tellme")).is_empty(), "old text dropped");
    assert_eq!(engine.search_handwriting_with_query(writing_engine::SearchQuery::new("me a little")).len(), 1);
}

/// Plan §11.12 #2: a first batch into an older reader's note stamps it and
/// turns the pages not in the batch back to unread, so the next batch (or the
/// next open) reads only those — a page pdf.js cannot read is the only one
/// left over, not the whole note again. The old text of the pages left over
/// leaves search until they are read.
#[test]
fn a_first_batch_stamps_the_note_and_leaves_only_the_rest_to_read() {
    use std::collections::HashMap;
    use writing_engine::storage::document_data::PDF_TEXT_READER;
    let mut engine = WritingEngine::from_document(pdf_note_read_by_reader_1());
    let results = engine.document_mut().store_pdf_text(&HashMap::from([(2, "둘째 쪽".to_string())]));
    let updates: Vec<(&str, &str)> = results.iter().map(|r| (r.page_id.as_str(), r.text.as_str())).collect();
    assert_eq!(updates, vec![("page_001", ""), ("page_002", "둘째 쪽")], "page 1's old entry is dropped");
    engine.apply_ocr_results(results);

    let document = engine.document();
    assert_eq!(document.pdf_text_reader, PDF_TEXT_READER);
    assert_eq!(document.pages[0].pdf_text, None);
    assert_eq!(document.pages[1].pdf_text.as_deref(), Some("둘째 쪽"));
    assert_eq!(document.pdf_pages_to_read(), vec![1]);
    assert!(engine.search_handwriting_with_query(writing_engine::SearchQuery::new("tellme")).is_empty());

    // The next batch fills what is left; an empty batch changes nothing.
    let mut document = engine.document().clone();
    assert!(document.store_pdf_text(&HashMap::new()).is_empty());
    assert_eq!(document.store_pdf_text(&HashMap::from([(1, "첫 쪽".to_string())])).len(), 1);
    assert!(document.pdf_pages_to_read().is_empty());
}

/// Junk the frontend read (glyph ids as control characters) is stored as
/// "read, nothing there", not indexed.
#[test]
fn junk_pdf_text_is_stored_as_empty() {
    use std::collections::HashMap;
    let mut document = pdf_note_read_by_reader_1();
    let results = document.store_pdf_text(&HashMap::from([(1, "\u{1}\u{2}\u{3}abc".to_string())]));
    assert_eq!(document.pages[0].pdf_text.as_deref(), Some(""));
    assert_eq!(results[0].text, "");
}
