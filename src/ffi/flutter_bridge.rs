use crate::engine::workspace_engine::{PageViewRequest, WorkspaceEngine};
use crate::engine::writing_engine::WritingEngine;
use crate::input::input_event::InputEvent;
use crate::pdf::pdf_export_model::PdfExportOptions;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::SearchQuery;

pub fn handle_pointer_event_json(
    engine: &mut WritingEngine,
    input_json: &str,
) -> Result<String, String> {
    let event: InputEvent = serde_json::from_str(input_json).map_err(|error| error.to_string())?;
    let packet = engine.handle_pointer_event(event);
    serde_json::to_string(&packet).map_err(|error| error.to_string())
}

pub fn save_document_json(engine: &WritingEngine) -> Result<String, String> {
    engine
        .save_document_json()
        .map_err(|error| error.to_string())
}

pub fn apply_ocr_result_json(engine: &mut WritingEngine, input_json: &str) -> Result<(), String> {
    let result: OcrResult = serde_json::from_str(input_json).map_err(|error| error.to_string())?;
    engine.apply_ocr_result(result);
    Ok(())
}

pub fn search_json(engine: &WritingEngine, query_json: &str) -> Result<String, String> {
    let query: SearchQuery = serde_json::from_str(query_json).map_err(|error| error.to_string())?;
    let results = engine.search_handwriting_with_query(query);
    serde_json::to_string(&results).map_err(|error| error.to_string())
}

pub fn export_pdf_bytes(
    engine: &WritingEngine,
    options_json: Option<&str>,
) -> Result<Vec<u8>, String> {
    let options = match options_json {
        Some(json) if !json.trim().is_empty() => {
            serde_json::from_str::<PdfExportOptions>(json).map_err(|error| error.to_string())?
        }
        _ => PdfExportOptions::default(),
    };
    engine
        .export_pdf(options)
        .map_err(|error| error.to_string())
}

pub fn dart_ffi_contract_json() -> &'static str {
    r#"{"engine":"opaque_pointer","strings":"utf8_c_string_returned_by_engine_and_freed_with_writing_engine_free_string","pdf_bytes":"ptr_len_capacity_returned_by_engine_and_freed_with_writing_engine_free_bytes"}"#
}

pub fn workspace_open_new_document_json(
    workspace: &mut WorkspaceEngine,
    input_json: &str,
) -> Result<(), String> {
    #[derive(serde::Deserialize)]
    struct OpenDocumentRequest {
        document_id: String,
        title: String,
        width: f32,
        height: f32,
    }

    let request: OpenDocumentRequest =
        serde_json::from_str(input_json).map_err(|error| error.to_string())?;
    workspace
        .open_new_document(
            request.document_id,
            request.title,
            request.width,
            request.height,
        )
        .map_err(|error| error.to_string())
}

pub fn workspace_handle_pointer_event_json(
    workspace: &mut WorkspaceEngine,
    input_json: &str,
) -> Result<String, String> {
    let event: InputEvent = serde_json::from_str(input_json).map_err(|error| error.to_string())?;
    let packet = workspace
        .handle_pointer_event(event)
        .map_err(|error| error.to_string())?;
    serde_json::to_string(&packet).map_err(|error| error.to_string())
}

pub fn workspace_render_pages_json(
    workspace: &mut WorkspaceEngine,
    requests_json: &str,
) -> Result<String, String> {
    let requests: Vec<PageViewRequest> =
        serde_json::from_str(requests_json).map_err(|error| error.to_string())?;
    let packets = workspace
        .render_pages(&requests)
        .map_err(|error| error.to_string())?;
    serde_json::to_string(&packets).map_err(|error| error.to_string())
}

pub fn workspace_search_all_json(
    workspace: &WorkspaceEngine,
    query_json: &str,
) -> Result<String, String> {
    let query: SearchQuery = serde_json::from_str(query_json).map_err(|error| error.to_string())?;
    let results = workspace.search_all_documents(query);
    serde_json::to_string(&results).map_err(|error| error.to_string())
}
