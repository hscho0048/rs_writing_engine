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
