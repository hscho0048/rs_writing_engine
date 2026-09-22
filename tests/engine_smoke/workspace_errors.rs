use super::*;
use writing_engine::{SearchResult, WorkspaceError, WorkspaceSearchResult};

#[test]
fn workspace_rejects_duplicate_and_invalid_documents() {
    let mut workspace = WorkspaceEngine::new();
    workspace
        .open_new_document("doc", "Document", 1080.0, 1920.0)
        .unwrap();

    assert_eq!(
        workspace.open_new_document("doc", "Duplicate", 1080.0, 1920.0),
        Err(WorkspaceError::DocumentAlreadyOpen("doc".to_string()))
    );
    assert!(matches!(
        workspace.open_document_json("not json"),
        Err(WorkspaceError::InvalidDocumentJson(_))
    ));
}

#[test]
fn workspace_reports_missing_document_and_page_without_mutation() {
    let mut workspace = WorkspaceEngine::new();
    workspace
        .open_new_document("doc", "Document", 1080.0, 1920.0)
        .unwrap();
    let active = workspace.active_document_id().map(str::to_string);

    assert_eq!(
        workspace.render_page("missing", "page_001"),
        Err(WorkspaceError::DocumentNotFound("missing".to_string()))
    );
    assert_eq!(
        workspace.render_page("doc", "page_missing"),
        Err(WorkspaceError::PageNotFound {
            document_id: "doc".to_string(),
            page_id: "page_missing".to_string(),
        })
    );
    assert_eq!(workspace.active_document_id(), active.as_deref());
}

#[test]
fn engine_lookup_errors_keep_the_document_not_found_message() {
    let mut workspace = WorkspaceEngine::new();
    let error = workspace.engine_mut_or_err("missing").unwrap_err();
    assert_eq!(String::from(error), "document not found: missing");
    assert!(workspace.engine_or_err("missing").is_err());
}

#[test]
fn rank_order_sorts_by_score_then_document_id() {
    let hit = |id: &str, score: f32| WorkspaceSearchResult {
        document_id: id.to_string(),
        result: SearchResult {
            page_id: String::new(),
            block_id: String::new(),
            text: String::new(),
            snippet: String::new(),
            bbox: Rect::default(),
            stroke_ids: Vec::new(),
            confidence: 0.0,
            score,
            match_ranges: Vec::new(),
        },
    };
    let mut results = vec![hit("b", 1.0), hit("a", 1.0), hit("c", 2.0)];
    results.sort_by(WorkspaceSearchResult::rank_order);
    let ids: Vec<_> = results.iter().map(|r| r.document_id.as_str()).collect();
    assert_eq!(ids, ["c", "a", "b"]);
}
