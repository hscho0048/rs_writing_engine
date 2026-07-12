use super::WritingEngine;
use crate::geometry::Rect;
use crate::history::operation_log::OperationLog;
use crate::history::undo_redo_manager::UndoRedoManager;
use crate::input::hover_state::HoverState;
use crate::input::pointer_state::PointerState;
use crate::render::render_cache::RenderCache;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::SearchIndex;
use crate::storage::document_data::DocumentData;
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

    pub fn from_document(document: DocumentData) -> Self {
        reserve_stroke_sequence_after(
            document
                .pages
                .iter()
                .flat_map(|page| page.strokes.iter().map(|stroke| stroke.stroke_id.as_str())),
        );
        let search_index = search_index_from_document_pdf_text(&document);
        let current_page_id = document
            .pages
            .first()
            .map(|page| page.page_id.clone())
            .unwrap_or_else(|| "page_001".to_string());
        Self {
            current_document: document,
            current_page_id,
            current_tool: ToolType::Pen,
            current_style: StrokeStyle::default(),
            active_stroke_builder: None,
            active_eraser_positions: std::collections::HashMap::new(),
            hover_state: HoverState::default(),
            undo_redo_manager: UndoRedoManager::default(),
            operation_log: OperationLog::default(),
            viewport: Viewport::default(),
            render_cache: RenderCache::default(),
            search_index,
            pointer_state: PointerState::default(),
            revision: 0,
            is_gesture_mode: false,
        }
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
            block_id: "pdf_text".to_string(),
            text: text.to_string(),
            confidence: 1.0,
            bbox: Rect::new(0.0, 0.0, page.width, page.height),
            stroke_ids: Vec::new(),
        });
    }
    search_index
}
