use std::collections::HashMap;

use crate::input::input_event::InputEvent;
use crate::pdf::pdf_export_model::PdfExportOptions;
use crate::render::render_packet::RenderPacket;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::{SearchQuery, SearchResult};
use crate::storage::document_data::DocumentData;

pub use super::workspace_types::{
    PageRenderResult, PageViewRequest, WorkspaceDocumentInfo, WorkspaceError, WorkspaceSearchResult,
};
use super::writing_engine::WritingEngine;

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

    /// Process a batch of pointer events in order, merging their packets into one
    /// (#6). Lets the frontend drain its coalesced pointer-move FIFO with a single
    /// IPC round-trip instead of one per sample. An empty batch yields an empty
    /// packet.
    pub fn handle_pointer_events(
        &mut self,
        events: Vec<InputEvent>,
    ) -> Result<RenderPacket, WorkspaceError> {
        let mut merged: Option<RenderPacket> = None;
        for event in events {
            let packet = self.handle_pointer_event(event)?;
            match merged.as_mut() {
                Some(accumulated) => accumulated.merge(packet),
                None => merged = Some(packet),
            }
        }
        Ok(merged.unwrap_or_else(|| RenderPacket::empty(String::new(), 0)))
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
