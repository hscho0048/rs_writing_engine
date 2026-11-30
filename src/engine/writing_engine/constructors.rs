use super::search_ops::{entry_is_stale, stroke_ids_by_page};
use super::WritingEngine;
use crate::geometry::Rect;
use crate::history::undo_redo_manager::UndoRedoManager;
use crate::pdf::pdf_text_extractor::looks_garbled;
use crate::input::pointer_state::PointerState;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::SearchIndex;
use crate::storage::document_data::{DocumentData, PDF_TEXT_READER};
use crate::stroke::stroke::reserve_stroke_sequence_after;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;
use crate::transform::viewport::Viewport;

impl WritingEngine {
    pub fn new(
        document_id: impl Into<String>,
        title: impl Into<String>,
        width: f32,
        height: f32,
    ) -> Self {
        let document = DocumentData::new(document_id, title, width, height);
        Self::from_document(document)
    }

    pub fn from_document(mut document: DocumentData) -> Self {
        reserve_stroke_sequence_after(
            document
                .pages
                .iter()
                .flat_map(|page| page.strokes.iter().map(|stroke| stroke.stroke_id.as_str())),
        );
        // `pdf_text` blocks are derived from `page.pdf_text` below on every load, so
        // they are no longer mirrored into the saved document. Documents written by
        // older builds may still carry them; drop them once here so they can neither
        // double-index nor shadow the freshly derived text.
        // Undecodable PDF text saved by earlier builds is dropped, so it is neither
        // indexed nor summarized and the page is read again (plan §10.2 #3).
        for page in &mut document.pages {
            if page.pdf_text.as_deref().is_some_and(looks_garbled) {
                page.pdf_text = None;
            }
        }
        // Pages an older reader found empty may have text the current one can
        // read (Korean through ToUnicode maps): mark them unread. Only in memory:
        // the host stamps `pdf_text_reader` when it reads them again and saves,
        // so a note with nothing to re-read is not rewritten just for being
        // opened (plan §11.4-4).
        if document.source_pdf_id.is_some() && document.pdf_text_reader < PDF_TEXT_READER {
            for page in &mut document.pages {
                if page.pdf_text.as_deref() == Some("") {
                    page.pdf_text = None;
                }
            }
        }
        // `local_ai_pdf_text` was the same PDF text written again by the OCR panel.
        document.search_blocks.retain(|block| {
            block.block_id != PDF_TEXT_BLOCK_ID && block.block_id != LEGACY_AI_PDF_TEXT_BLOCK_ID
        });
        let search_index = Self::search_index_for_document(&document);
        let current_page_id = document
            .pages
            .first()
            .map(|page| page.page_id.clone())
            .unwrap_or_else(|| "page_001".to_string());
        Self {
            current_document: document,
            current_page_id,
            palm_rejection_ms: 0,
            current_tool: ToolType::Pen,
            current_style: StrokeStyle::default(),
            active_stroke: None,
            active_stroke_builder: None,
            active_eraser_positions: std::collections::HashMap::new(),
            undo_redo_manager: UndoRedoManager::default(),
            viewport: Viewport::default(),
            search_index,
            pointer_state: PointerState::default(),
            revision: 0,
            scribble_erase_enabled: true,
            hold_snap_ms: 400,
            hold_snap: Default::default(),
        }
    }

    /// The search index `from_document` builds for `document` — PDF text seeded
    /// per page, then the saved OCR blocks — without building an engine. Library
    /// search caches it per closed document.
    pub fn search_index_for_document(document: &DocumentData) -> SearchIndex {
        let mut search_index = search_index_from_document_pdf_text(document);
        // Saved OCR blocks go on top of the PDF-text seeding. They can no longer
        // collide with it, nor with each other (they are mirrored from an index that
        // already deduped on (page_id, block_id)), so a plain extend is enough and
        // keeps opening a document linear in block count. Legacy `pdf_text` blocks
        // are skipped here as `from_document` drops them before this runs.
        // Blocks whose ink was erased since they were saved are dropped here too
        // (see `entry_is_stale`), so they stop riding along in every save.
        let pages = stroke_ids_by_page(document, &document.search_blocks);
        search_index.entries.extend(
            document
                .search_blocks
                .iter()
                .filter(|block| {
                    block.block_id != PDF_TEXT_BLOCK_ID
                        && block.block_id != LEGACY_AI_PDF_TEXT_BLOCK_ID
                })
                .filter(|block| !entry_is_stale(block, pages.get(block.page_id.as_str())))
                .cloned(),
        );
        search_index
    }

    pub fn document(&self) -> &DocumentData {
        &self.current_document
    }

    pub fn document_mut(&mut self) -> &mut DocumentData {
        &mut self.current_document
    }

    pub fn current_page_id(&self) -> &str {
        &self.current_page_id
    }
}

/// Block id of the per-page search entry derived from a page's imported PDF text.
/// Derived on load, never persisted — see `from_document` above and
/// `WritingEngine::mirror_search_index_into_document`.
pub(super) const PDF_TEXT_BLOCK_ID: &str = "pdf_text";
/// Dropped on load: older OCR panels stored the PDF text a second time under it.
const LEGACY_AI_PDF_TEXT_BLOCK_ID: &str = "local_ai_pdf_text";

fn search_index_from_document_pdf_text(document: &DocumentData) -> SearchIndex {
    let mut search_index = SearchIndex::default();
    for page in &document.pages {
        let Some(text) = page
            .pdf_text
            .as_ref()
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
        else {
            continue;
        };
        search_index.apply_ocr_result(OcrResult {
            page_id: page.page_id.clone(),
            block_id: PDF_TEXT_BLOCK_ID.to_string(),
            text: text.to_string(),
            confidence: 1.0,
            bbox: Rect::new(0.0, 0.0, page.width, page.height),
            stroke_ids: Vec::new(),
        });
    }
    search_index
}
