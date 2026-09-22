use std::fmt;

use serde::{Deserialize, Serialize};

use crate::pdf::pdf_writer::PdfExportError;
use crate::render::render_packet::RenderPacket;
use crate::search::search_index::SearchResult;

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

impl WorkspaceSearchResult {
    /// Best score first; equal scores by document id, so the order is stable
    /// across the open-workspace and closed-library halves of a search.
    pub fn rank_order(left: &Self, right: &Self) -> std::cmp::Ordering {
        right
            .result
            .score
            .partial_cmp(&left.result.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.document_id.cmp(&right.document_id))
    }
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

impl From<WorkspaceError> for String {
    fn from(error: WorkspaceError) -> Self {
        error.to_string()
    }
}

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
