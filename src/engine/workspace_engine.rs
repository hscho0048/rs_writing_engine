use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::input::input_event::InputEvent;
use crate::pdf::pdf_export_model::PdfExportOptions;
use crate::pdf::pdf_writer::PdfExportError;
use crate::render::render_packet::RenderPacket;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::{SearchQuery, SearchResult};
use crate::storage::document_data::DocumentData;

use super::writing_engine::WritingEngine;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageViewRequest {
    pub document_id: String,
    pub page_id: String,
}

impl PageViewRequest {
    pub fn new(document_id: impl Into<String>, page_id: impl Into<String>) -> Self {
        Self {
            document_id: document_id.into(),
            page_id: page_id.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageRenderResult {
    pub document_id: String,
    pub page_id: String,
    pub packet: RenderPacket,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSearchResult {
    pub document_id: String,
    pub result: SearchResult,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceDocumentInfo {
    pub document_id: String,
    pub title: String,
    pub page_count: usize,
    pub current_page_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceError {
    DocumentAlreadyOpen(String),
    DocumentNotFound(String),
    PageNotFound {
        document_id: String,
        page_id: String,
    },
    InvalidDocumentJson(String),
    Serialization(String),
    Pdf(String),
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DocumentAlreadyOpen(document_id) => {
                write!(formatter, "document already open: {document_id}")
            }
            Self::DocumentNotFound(document_id) => {
                write!(formatter, "document not found: {document_id}")
            }
            Self::PageNotFound {
                document_id,
                page_id,
            } => write!(formatter, "page not found: {document_id}/{page_id}"),
            Self::InvalidDocumentJson(message) => {
                write!(formatter, "invalid document json: {message}")
            }
            Self::Serialization(message) => write!(formatter, "serialization failed: {message}"),
            Self::Pdf(message) => write!(formatter, "pdf export failed: {message}"),
        }
    }
}

impl std::error::Error for WorkspaceError {}

impl From<serde_json::Error> for WorkspaceError {
    fn from(error: serde_json::Error) -> Self {
        Self::Serialization(error.to_string())
    }
}

impl From<PdfExportError> for WorkspaceError {
    fn from(error: PdfExportError) -> Self {
        Self::Pdf(error.to_string())
    }
}

#[derive(Debug, Default)]
pub struct WorkspaceEngine {
    documents: HashMap<String, WritingEngine>,
    active_document_id: Option<String>,
}

impl WorkspaceEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open_new_document(
        &mut self,
        document_id: impl Into<String>,
        title: impl Into<String>,
        width: f32,
        height: f32,
    ) -> Result<(), WorkspaceError> {
        let document_id = document_id.into();
        if self.documents.contains_key(&document_id) {
            return Err(WorkspaceError::DocumentAlreadyOpen(document_id));
        }
        let engine = WritingEngine::new(document_id.clone(), title, width, height);
        self.documents.insert(document_id.clone(), engine);
        if self.active_document_id.is_none() {
            self.active_document_id = Some(document_id);
        }
        Ok(())
    }

    pub fn open_document(&mut self, document: DocumentData) -> Result<(), WorkspaceError> {
        let document_id = document.document_id.clone();
        if self.documents.contains_key(&document_id) {
            return Err(WorkspaceError::DocumentAlreadyOpen(document_id));
        }
        self.documents
            .insert(document_id.clone(), WritingEngine::from_document(document));
        if self.active_document_id.is_none() {
            self.active_document_id = Some(document_id);
        }
        Ok(())
    }

    pub fn open_document_json(&mut self, json: &str) -> Result<(), WorkspaceError> {
        let document: DocumentData = serde_json::from_str(json)
            .map_err(|error| WorkspaceError::InvalidDocumentJson(error.to_string()))?;
        self.open_document(document)
    }

    pub fn close_document(&mut self, document_id: &str) -> Result<DocumentData, WorkspaceError> {
        let engine = self
            .documents
            .remove(document_id)
            .ok_or_else(|| WorkspaceError::DocumentNotFound(document_id.to_string()))?;
        if self.active_document_id.as_deref() == Some(document_id) {
            self.active_document_id = self.documents.keys().next().cloned();
        }
        Ok(engine.document().clone())
    }

    pub fn set_active_document(&mut self, document_id: &str) -> Result<(), WorkspaceError> {
        if !self.documents.contains_key(document_id) {
            return Err(WorkspaceError::DocumentNotFound(document_id.to_string()));
        }
        self.active_document_id = Some(document_id.to_string());
        Ok(())
    }

    pub fn active_document_id(&self) -> Option<&str> {
        self.active_document_id.as_deref()
    }

    pub fn document_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.documents.keys().cloned().collect();
        ids.sort();
        ids
    }

    pub fn document_infos(&self) -> Vec<WorkspaceDocumentInfo> {
        let mut infos: Vec<WorkspaceDocumentInfo> = self
            .documents
            .iter()
            .map(|(document_id, engine)| WorkspaceDocumentInfo {
                document_id: document_id.clone(),
                title: engine.document().title.clone(),
                page_count: engine
                    .document()
                    .pages
                    .iter()
                    .filter(|page| !page.is_deleted)
                    .count(),
                current_page_id: engine.current_page_id().to_string(),
            })
            .collect();
        infos.sort_by(|left, right| left.document_id.cmp(&right.document_id));
        infos
    }

    pub fn engine(&self, document_id: &str) -> Option<&WritingEngine> {
        self.documents.get(document_id)
    }

    pub fn engine_mut(&mut self, document_id: &str) -> Option<&mut WritingEngine> {
        self.documents.get_mut(document_id)
    }

    pub fn handle_pointer_event(
        &mut self,
        event: InputEvent,
    ) -> Result<RenderPacket, WorkspaceError> {
        let document_id = event.document_id.clone();
        let engine = self
            .documents
            .get_mut(&document_id)
            .ok_or_else(|| WorkspaceError::DocumentNotFound(document_id.clone()))?;
        Ok(engine.handle_pointer_event(event))
    }

    pub fn add_page(
        &mut self,
        document_id: &str,
        page_id: impl Into<String>,
        width: f32,
        height: f32,
    ) -> Result<RenderPacket, WorkspaceError> {
        let engine = self
            .documents
            .get_mut(document_id)
            .ok_or_else(|| WorkspaceError::DocumentNotFound(document_id.to_string()))?;
        Ok(engine.add_page(page_id, width, height))
    }

    pub fn render_page(
        &mut self,
        document_id: &str,
        page_id: &str,
    ) -> Result<RenderPacket, WorkspaceError> {
        let engine = self
            .documents
            .get_mut(document_id)
            .ok_or_else(|| WorkspaceError::DocumentNotFound(document_id.to_string()))?;
        if engine.document().get_page(page_id).is_none() {
            return Err(WorkspaceError::PageNotFound {
                document_id: document_id.to_string(),
                page_id: page_id.to_string(),
            });
        }
        // Render without mutating the engine's current page; rendering a page for
        // display must not change which page receives input.
        Ok(engine.render_page(page_id))
    }

    pub fn render_pages(
        &mut self,
        requests: &[PageViewRequest],
    ) -> Result<Vec<PageRenderResult>, WorkspaceError> {
        requests
            .iter()
            .map(|request| {
                let packet = self.render_page(&request.document_id, &request.page_id)?;
                Ok(PageRenderResult {
                    document_id: request.document_id.clone(),
                    page_id: request.page_id.clone(),
                    packet,
                })
            })
            .collect()
    }

    pub fn apply_ocr_result(
        &mut self,
        document_id: &str,
        result: OcrResult,
    ) -> Result<(), WorkspaceError> {
        let engine = self
            .documents
            .get_mut(document_id)
            .ok_or_else(|| WorkspaceError::DocumentNotFound(document_id.to_string()))?;
        engine.apply_ocr_result(result);
        Ok(())
    }

    pub fn search_document(
        &self,
        document_id: &str,
        query: SearchQuery,
    ) -> Result<Vec<SearchResult>, WorkspaceError> {
        let engine = self
            .documents
            .get(document_id)
            .ok_or_else(|| WorkspaceError::DocumentNotFound(document_id.to_string()))?;
        Ok(engine.search_handwriting_with_query(query))
    }

    pub fn search_all_documents(&self, query: SearchQuery) -> Vec<WorkspaceSearchResult> {
        let mut results = Vec::new();
        for (document_id, engine) in &self.documents {
            results.extend(
                engine
                    .search_handwriting_with_query(query.clone())
                    .into_iter()
                    .map(|result| WorkspaceSearchResult {
                        document_id: document_id.clone(),
                        result,
                    }),
            );
        }
        results.sort_by(|left, right| {
            right
                .result
                .score
                .partial_cmp(&left.result.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.document_id.cmp(&right.document_id))
        });
        results
    }

    pub fn export_pdf(
        &self,
        document_id: &str,
        options: PdfExportOptions,
    ) -> Result<Vec<u8>, WorkspaceError> {
        let engine = self
            .documents
            .get(document_id)
            .ok_or_else(|| WorkspaceError::DocumentNotFound(document_id.to_string()))?;
        Ok(engine.export_pdf(options)?)
    }

    pub fn save_document_json(&self, document_id: &str) -> Result<String, WorkspaceError> {
        let engine = self
            .documents
            .get(document_id)
            .ok_or_else(|| WorkspaceError::DocumentNotFound(document_id.to_string()))?;
        Ok(engine.save_document_json()?)
    }
}
