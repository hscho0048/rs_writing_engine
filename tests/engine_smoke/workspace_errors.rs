use super::*;
use writing_engine::WorkspaceError;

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
