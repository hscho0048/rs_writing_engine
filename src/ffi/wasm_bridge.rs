use crate::engine::workspace_engine::{PageViewRequest, WorkspaceEngine};
use crate::engine::writing_engine::WritingEngine;
use crate::input::input_event::InputEvent;
use crate::pdf::pdf_export_model::PdfExportOptions;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::SearchQuery;

pub fn create_wasm_engine() -> WritingEngine {
    WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0)
}

#[cfg(feature = "wasm")]
use wasm_bindgen::prelude::*;

#[cfg_attr(feature = "wasm", wasm_bindgen)]
pub struct WasmWritingEngine {
    inner: WritingEngine,
}

#[cfg_attr(feature = "wasm", wasm_bindgen)]
impl WasmWritingEngine {
    #[cfg_attr(feature = "wasm", wasm_bindgen(constructor))]
    pub fn new(document_id: &str, title: &str, width: f32, height: f32) -> Self {
        Self {
            inner: WritingEngine::new(document_id, title, width, height),
        }
    }

    pub fn handle_pointer_event_json(&mut self, input_json: &str) -> Result<String, String> {
        let event: InputEvent =
            serde_json::from_str(input_json).map_err(|error| error.to_string())?;
        let packet = self.inner.handle_pointer_event(event);
        serde_json::to_string(&packet).map_err(|error| error.to_string())
    }

    pub fn save_document_json(&self) -> Result<String, String> {
        self.inner
            .save_document_json()
            .map_err(|error| error.to_string())
    }

    pub fn apply_ocr_result_json(&mut self, input_json: &str) -> Result<(), String> {
        let result: OcrResult =
            serde_json::from_str(input_json).map_err(|error| error.to_string())?;
        self.inner.apply_ocr_result(result);
        Ok(())
    }

    pub fn search_json(&self, query_json: &str) -> Result<String, String> {
        let query: SearchQuery =
            serde_json::from_str(query_json).map_err(|error| error.to_string())?;
        let results = self.inner.search_handwriting_with_query(query);
        serde_json::to_string(&results).map_err(|error| error.to_string())
    }

    pub fn export_pdf_bytes(&self, options_json: Option<String>) -> Result<Vec<u8>, String> {
        let options = match options_json {
            Some(json) if !json.trim().is_empty() => {
                serde_json::from_str::<PdfExportOptions>(&json)
                    .map_err(|error| error.to_string())?
            }
            _ => PdfExportOptions::default(),
        };
        self.inner
            .export_pdf(options)
            .map_err(|error| error.to_string())
    }

    pub fn document_json_schema_hint(&self) -> String {
        r#"{"input":"InputEvent JSON","output":"RenderPacket JSON","search":"SearchQuery JSON -> SearchResult[] JSON","pdf":"Uint8Array PDF bytes"}"#.to_string()
    }
}

impl Default for WasmWritingEngine {
    fn default() -> Self {
        Self {
            inner: create_wasm_engine(),
        }
    }
}

#[cfg_attr(feature = "wasm", wasm_bindgen)]
pub struct WasmWorkspaceEngine {
    inner: WorkspaceEngine,
}

#[cfg_attr(feature = "wasm", wasm_bindgen)]
impl WasmWorkspaceEngine {
    #[cfg_attr(feature = "wasm", wasm_bindgen(constructor))]
    pub fn new() -> Self {
        Self {
            inner: WorkspaceEngine::new(),
        }
    }

    pub fn open_new_document_json(&mut self, input_json: &str) -> Result<(), String> {
        #[derive(serde::Deserialize)]
        struct OpenDocumentRequest {
            document_id: String,
            title: String,
            width: f32,
            height: f32,
        }

        let request: OpenDocumentRequest =
            serde_json::from_str(input_json).map_err(|error| error.to_string())?;
        self.inner
            .open_new_document(
                request.document_id,
                request.title,
                request.width,
                request.height,
            )
            .map_err(|error| error.to_string())
    }

    pub fn open_document_json(&mut self, document_json: &str) -> Result<(), String> {
        self.inner
            .open_document_json(document_json)
            .map_err(|error| error.to_string())
    }

    pub fn close_document(&mut self, document_id: &str) -> Result<String, String> {
        let document = self
            .inner
            .close_document(document_id)
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&document).map_err(|error| error.to_string())
    }

    pub fn document_infos_json(&self) -> Result<String, String> {
        serde_json::to_string(&self.inner.document_infos()).map_err(|error| error.to_string())
    }

    pub fn handle_pointer_event_json(&mut self, input_json: &str) -> Result<String, String> {
        let event: InputEvent =
            serde_json::from_str(input_json).map_err(|error| error.to_string())?;
        let packet = self
            .inner
            .handle_pointer_event(event)
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&packet).map_err(|error| error.to_string())
    }

    pub fn render_pages_json(&mut self, requests_json: &str) -> Result<String, String> {
        let requests: Vec<PageViewRequest> =
            serde_json::from_str(requests_json).map_err(|error| error.to_string())?;
        let results = self
            .inner
            .render_pages(&requests)
            .map_err(|error| error.to_string())?;
        serde_json::to_string(&results).map_err(|error| error.to_string())
    }

    pub fn apply_ocr_result_json(
        &mut self,
        document_id: &str,
        input_json: &str,
    ) -> Result<(), String> {
        let result: OcrResult =
            serde_json::from_str(input_json).map_err(|error| error.to_string())?;
        self.inner
            .apply_ocr_result(document_id, result)
            .map_err(|error| error.to_string())
    }

    pub fn search_all_json(&self, query_json: &str) -> Result<String, String> {
        let query: SearchQuery =
            serde_json::from_str(query_json).map_err(|error| error.to_string())?;
        let results = self.inner.search_all_documents(query);
        serde_json::to_string(&results).map_err(|error| error.to_string())
    }

    pub fn export_pdf_bytes(
        &self,
        document_id: &str,
        options_json: Option<String>,
    ) -> Result<Vec<u8>, String> {
        let options = match options_json {
            Some(json) if !json.trim().is_empty() => {
                serde_json::from_str::<PdfExportOptions>(&json)
                    .map_err(|error| error.to_string())?
            }
            _ => PdfExportOptions::default(),
        };
        self.inner
            .export_pdf(document_id, options)
            .map_err(|error| error.to_string())
    }
}

impl Default for WasmWorkspaceEngine {
    fn default() -> Self {
        Self::new()
    }
}
