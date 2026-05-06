use crate::eraser::eraser_engine::EraserEngine;
use crate::eraser::stroke_splitter::split_stroke_at_eraser_contact;
use crate::geometry::{Point, Rect};
use crate::history::command::Command;
use crate::history::operation_log::OperationLog;
use crate::history::undo_redo_manager::UndoRedoManager;
use crate::input::hover_state::HoverState;
use crate::input::input_event::{InputEvent, InputEventType, PointerType};
use crate::input::pointer_state::PointerState;
use crate::input::touch_blocker::{InputDisposition, TouchBlocker};
use crate::pdf::pdf_export_model::PdfExportOptions;
use crate::pdf::pdf_writer::{export_document_to_pdf, PdfExportError};
use crate::render::render_cache::RenderCache;
use crate::render::render_item::RenderItem;
use crate::render::render_packet::RenderPacket;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::{SearchIndex, SearchQuery, SearchResult};
use crate::selection::lasso_selection::LassoPath;
use crate::selection::selection_engine::select_by_lasso;
use crate::storage::deserializer;
use crate::storage::document_data::DocumentData;
use crate::storage::serializer;
use crate::stroke::stroke::Stroke;
use crate::stroke::stroke_builder::StrokeBuilder;
use crate::stroke::stroke_point::StrokePoint;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;
use crate::tool::{
    brush_tool, fountain_pen_tool, highlighter_tool, marker_tool, pen_tool, pencil_tool, text_tool,
};
use crate::transform::coordinate_mapper::screen_to_page;
use crate::transform::viewport::Viewport;

#[derive(Debug)]
pub struct WritingEngine {
    current_document: DocumentData,
    current_page_id: String,
    current_tool: ToolType,
    current_style: StrokeStyle,
    active_stroke_builder: Option<StrokeBuilder>,
    hover_state: HoverState,
    undo_redo_manager: UndoRedoManager,
    operation_log: OperationLog,
    viewport: Viewport,
    render_cache: RenderCache,
    search_index: SearchIndex,
    pointer_state: PointerState,
    revision: u64,
    is_gesture_mode: bool,
}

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
            hover_state: HoverState::default(),
            undo_redo_manager: UndoRedoManager::default(),
            operation_log: OperationLog::default(),
            viewport: Viewport::default(),
            render_cache: RenderCache::default(),
            search_index: SearchIndex::default(),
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

    pub fn add_page(
        &mut self,
        page_id: impl Into<String>,
        width: f32,
        height: f32,
    ) -> RenderPacket {
        let page_id = page_id.into();
        self.current_document.ensure_page(&page_id, width, height);
        self.current_page_id = page_id.clone();
        RenderPacket::full_page(page_id, &[], self.bump_revision())
    }

    pub fn set_current_page(&mut self, page_id: &str) -> RenderPacket {
        let Some(page) = self.current_document.get_page(page_id) else {
            return self.empty_current_page_packet();
        };
        let strokes = page.strokes.clone();
        self.current_page_id = page_id.to_string();
        let revision = self.bump_revision();
        RenderPacket::full_page(page_id.to_string(), &strokes, revision)
    }

    pub fn soft_delete_page(&mut self, page_id: &str) -> bool {
        let deleted = self
            .current_document
            .pages
            .iter_mut()
            .find(|page| page.page_id == page_id)
            .map(|page| {
                page.is_deleted = true;
                true
            })
            .unwrap_or(false);
        if deleted && self.current_page_id == page_id {
            self.current_page_id = self
                .current_document
                .pages
                .iter()
                .find(|page| !page.is_deleted)
                .map(|page| page.page_id.clone())
                .unwrap_or_else(|| "page_001".to_string());
        }
        deleted
    }

    pub fn render_current_page(&mut self) -> RenderPacket {
        let Some(page) = self.current_document.get_page(&self.current_page_id) else {
            return self.empty_current_page_packet();
        };
        let page_id = self.current_page_id.clone();
        let strokes = page.strokes.clone();
        let revision = self.bump_revision();
        RenderPacket::full_page(page_id, &strokes, revision)
    }

    pub fn set_tool(&mut self, tool_type: ToolType) {
        self.current_style = Self::default_style_for_tool(&tool_type);
        self.current_tool = tool_type;
    }

    fn default_style_for_tool(tool_type: &ToolType) -> StrokeStyle {
        match tool_type {
            ToolType::Pen | ToolType::Ballpoint => pen_tool::default_style(),
            ToolType::FountainPen => fountain_pen_tool::default_style(),
            ToolType::Pencil => pencil_tool::default_style(),
            ToolType::Marker => marker_tool::default_style(),
            ToolType::Highlighter => highlighter_tool::default_style(),
            ToolType::Brush => brush_tool::default_style(),
            ToolType::Eraser => StrokeStyle::pen("#FFFFFF", 24.0),
            ToolType::Lasso => StrokeStyle::pen("#22685F", 2.0),
            ToolType::Shape => StrokeStyle::pen("#1D4ED8", 4.0),
            ToolType::Text => {
                let options = text_tool::TextToolOptions::default();
                StrokeStyle::pen(options.default_color, options.default_font_size)
            }
        }
    }

    pub fn set_style(&mut self, style: StrokeStyle) {
        self.current_style = style;
    }

    pub fn set_gesture_mode(&mut self, enabled: bool) {
        self.is_gesture_mode = enabled;
    }

    pub fn handle_pointer_event(&mut self, event: InputEvent) -> RenderPacket {
        self.viewport = event.viewport();
        if !event.page_id.is_empty() {
            self.current_page_id = event.page_id.clone();
        }

        let disposition = TouchBlocker::classify(&event, &self.pointer_state, self.is_gesture_mode);

        self.pointer_state.update(&event);

        if !matches!(disposition, InputDisposition::Draw) {
            return self.empty_event_packet(&event);
        }

        if let Some(tool_type) = event.tool_type.clone() {
            self.set_tool(tool_type);
        }

        let base_tool = self.current_tool.clone();
        let base_style = self.current_style.clone();
        let temporary_tool = Self::temporary_tool_for_event(&event);
        if let Some(tool_type) = temporary_tool.clone() {
            self.set_tool(tool_type);
        }

        let packet = match &event.event_type {
            InputEventType::PointerHover => self.handle_hover(event),
            InputEventType::PointerLeave | InputEventType::PointerCancel => {
                self.hover_state.clear();
                self.active_stroke_builder = None;
                self.empty_current_page_packet()
            }
            _ if self.current_tool.is_writing_tool() => self.handle_writing_event(event),
            _ if matches!(self.current_tool, ToolType::Shape) => self.handle_shape_event(event),
            _ if matches!(self.current_tool, ToolType::Text) => self.handle_text_event(event),
            _ if matches!(self.current_tool, ToolType::Eraser) => self.handle_eraser_event(event),
            _ if matches!(self.current_tool, ToolType::Lasso) => self.handle_lasso_event(event),
            _ => self.empty_current_page_packet(),
        };

        if temporary_tool.is_some() {
            self.current_tool = base_tool;
            self.current_style = base_style;
        }

        packet
    }

    pub fn undo(&mut self) -> RenderPacket {
        let Some(command) = self.undo_redo_manager.pop_undo() else {
            return self.empty_current_page_packet();
        };
        let packet = self.apply_undo(&command);
        self.undo_redo_manager.push_redo(command);
        packet
    }

    pub fn redo(&mut self) -> RenderPacket {
        let Some(command) = self.undo_redo_manager.pop_redo() else {
            return self.empty_current_page_packet();
        };
        let packet = self.apply_redo(&command);
        self.undo_redo_manager.push_undo(command);
        packet
    }

    pub fn can_undo(&self) -> bool {
        self.undo_redo_manager.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo_redo_manager.can_redo()
    }

    pub fn save_document_json(&self) -> Result<String, serde_json::Error> {
        serializer::to_json(&self.current_document)
    }

    pub fn load_document_json(json: &str) -> Result<Self, serde_json::Error> {
        let document = deserializer::from_json(json)?;
        Ok(Self::from_document(document))
    }

    pub fn apply_ocr_result(&mut self, result: OcrResult) {
        self.search_index.apply_ocr_result(result);
    }

    pub fn apply_ocr_results(&mut self, results: impl IntoIterator<Item = OcrResult>) {
        self.search_index.apply_ocr_results(results);
    }

    pub fn search_handwriting(&self, text: &str) -> Vec<SearchResult> {
        self.search_index.search_text(text)
    }

    pub fn search_handwriting_with_query(&self, query: SearchQuery) -> Vec<SearchResult> {
        self.search_index.search(&query)
    }

    pub fn search_index(&self) -> &SearchIndex {
        &self.search_index
    }

    pub fn search_index_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&self.search_index)
    }

    pub fn export_pdf(&self, options: PdfExportOptions) -> Result<Vec<u8>, PdfExportError> {
        export_document_to_pdf(&self.current_document, &options, &self.search_index.entries)
    }

    fn handle_hover(&mut self, event: InputEvent) -> RenderPacket {
        let page_point = self.to_page_point(&event);
        self.hover_state.pointer_id = Some(event.pointer_id);
        self.hover_state.page_id = Some(event.page_id.clone());
        self.hover_state.position = Some(page_point);
        self.hover_state.tool_type = Some(self.current_tool.clone());
        self.hover_state.radius = self.current_style.width / 2.0;
        self.empty_event_packet(&event)
    }

    fn handle_writing_event(&mut self, event: InputEvent) -> RenderPacket {
        if !Self::accepts_drawing_pointer(&event) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let stroke_point = StrokePoint::from_event(&event, page_point.x, page_point.y);

        match &event.event_type {
            InputEventType::PointerDown => {
                let mut builder = StrokeBuilder::new(
                    event.page_id.clone(),
                    self.current_tool.clone(),
                    self.current_style.clone(),
                    event.timestamp,
                );
                builder.add_point(stroke_point);
                let preview = builder.build_preview();
                self.active_stroke_builder = Some(builder);
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerMove => {
                let Some(builder) = self.active_stroke_builder.as_mut() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let preview = builder.build_preview();
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerUp => {
                let Some(mut builder) = self.active_stroke_builder.take() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let Some(stroke) = builder.finish() else {
                    return self.empty_event_packet(&event);
                };
                self.commit_stroke(stroke, event.timestamp)
            }
            _ => self.empty_event_packet(&event),
        }
    }

    fn handle_eraser_event(&mut self, event: InputEvent) -> RenderPacket {
        if !matches!(
            &event.event_type,
            InputEventType::PointerDown | InputEventType::PointerMove
        ) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let eraser = EraserEngine {
            radius: (self.current_style.width.max(12.0)) / 2.0,
        };
        let Some(page) = self.current_document.get_page(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        let hit_strokes = eraser.hit_strokes(page, page_point);
        if hit_strokes.is_empty() {
            return self.empty_event_packet(&event);
        }

        let mut deleted_ids = Vec::new();
        let mut dirty_rects = Vec::new();
        let mut replacement_strokes = Vec::new();
        let mut commands = Vec::new();

        for original in hit_strokes.into_iter().cloned() {
            let replacements = split_stroke_at_eraser_contact(&original, page_point, eraser.radius);
            deleted_ids.push(original.stroke_id.clone());
            dirty_rects.push(original.bounding_box);
            replacement_strokes.extend(replacements.clone());
            commands.push(Command::ReplaceStroke {
                page_id: event.page_id.clone(),
                original,
                replacements,
            });
        }

        let Some(page_mut) = self.current_document.get_page_mut(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        for command in &commands {
            if let Command::ReplaceStroke {
                original,
                replacements,
                ..
            } = command
            {
                page_mut.replace_stroke(&original.stroke_id, replacements.clone());
                self.render_cache.remove(&original.stroke_id);
                for replacement in replacements {
                    self.render_cache
                        .upsert(RenderItem::from_stroke(replacement, false));
                }
            }
        }

        let command = if commands.len() == 1 {
            commands.remove(0)
        } else {
            Command::Batch { commands }
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, event.timestamp);

        RenderPacket::replacement(
            event.page_id,
            deleted_ids,
            &replacement_strokes,
            dirty_rects,
            self.bump_revision(),
        )
    }

    fn handle_shape_event(&mut self, event: InputEvent) -> RenderPacket {
        if !Self::accepts_drawing_pointer(&event) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let stroke_point = StrokePoint::from_event(&event, page_point.x, page_point.y);

        match &event.event_type {
            InputEventType::PointerDown => {
                let mut builder = StrokeBuilder::new(
                    event.page_id.clone(),
                    ToolType::Shape,
                    self.current_style.clone(),
                    event.timestamp,
                );
                builder.add_point(stroke_point);
                let Some(preview) = builder.build_line_preview() else {
                    return self.empty_event_packet(&event);
                };
                self.active_stroke_builder = Some(builder);
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerMove => {
                let Some(builder) = self.active_stroke_builder.as_mut() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let Some(preview) = builder.build_line_preview() else {
                    return self.empty_event_packet(&event);
                };
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerUp => {
                let Some(mut builder) = self.active_stroke_builder.take() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let Some(stroke) = builder.finish_line() else {
                    return self.empty_event_packet(&event);
                };
                self.commit_stroke(stroke, event.timestamp)
            }
            _ => self.empty_event_packet(&event),
        }
    }

    fn handle_text_event(&mut self, event: InputEvent) -> RenderPacket {
        if !matches!(&event.event_type, InputEventType::PointerDown) {
            return self.empty_event_packet(&event);
        }
        if !Self::accepts_drawing_pointer(&event) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let stroke_point = StrokePoint::from_event(&event, page_point.x, page_point.y);
        let stroke = StrokeBuilder::new(
            event.page_id.clone(),
            ToolType::Text,
            self.current_style.clone(),
            event.timestamp,
        )
        .tap_point(stroke_point)
        .finish()
        .expect("text anchor builder contains one point");
        self.commit_stroke(stroke, event.timestamp)
    }

    fn handle_lasso_event(&mut self, event: InputEvent) -> RenderPacket {
        if !Self::accepts_drawing_pointer(&event) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let stroke_point = StrokePoint::from_event(&event, page_point.x, page_point.y);

        match &event.event_type {
            InputEventType::PointerDown => {
                let mut builder = StrokeBuilder::new(
                    event.page_id.clone(),
                    ToolType::Lasso,
                    self.current_style.clone(),
                    event.timestamp,
                );
                builder.add_point(stroke_point);
                let preview = builder.build_preview();
                self.active_stroke_builder = Some(builder);
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerMove => {
                let Some(builder) = self.active_stroke_builder.as_mut() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let preview = builder.build_preview();
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerUp => {
                let Some(mut builder) = self.active_stroke_builder.take() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let Some(lasso_stroke) = builder.finish() else {
                    return self.empty_event_packet(&event);
                };
                let lasso = LassoPath {
                    points: lasso_stroke
                        .points
                        .iter()
                        .map(|point| Point::new(point.x, point.y))
                        .collect(),
                };
                let selected_stroke_ids = self
                    .current_document
                    .get_page(&event.page_id)
                    .map(|page| select_by_lasso(page, &lasso).selected_stroke_ids)
                    .unwrap_or_default();

                if let Some(page) = self.current_document.get_page_mut(&event.page_id) {
                    page.selected_stroke_ids = selected_stroke_ids.clone();
                }

                RenderPacket::selection(
                    event.page_id,
                    selected_stroke_ids,
                    vec![lasso_stroke.stroke_id],
                    self.bump_revision(),
                )
            }
            _ => self.empty_event_packet(&event),
        }
    }

    fn commit_stroke(&mut self, stroke: Stroke, timestamp: u64) -> RenderPacket {
        let page_id = stroke.page_id.clone();
        self.current_document
            .ensure_page(&page_id, 1080.0, 1920.0)
            .add_stroke(stroke.clone());

        let item = RenderItem::from_stroke(&stroke, false);
        self.render_cache.upsert(item);

        let command = Command::AddStroke {
            page_id: page_id.clone(),
            stroke: stroke.clone(),
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, timestamp);

        RenderPacket::from_stroke(&stroke, false, self.bump_revision())
    }

    fn apply_undo(&mut self, command: &Command) -> RenderPacket {
        match command {
            Command::Batch { commands } => {
                let mut packet = self.empty_current_page_packet();
                for command in commands.iter().rev() {
                    packet = self.apply_undo(command);
                }
                packet
            }
            Command::AddStroke { page_id, stroke } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.remove_stroke(&stroke.stroke_id);
                }
                self.render_cache.remove(&stroke.stroke_id);
                RenderPacket::deletion(
                    page_id.clone(),
                    vec![stroke.stroke_id.clone()],
                    vec![stroke.bounding_box],
                    self.bump_revision(),
                )
            }
            Command::DeleteStroke { page_id, strokes }
            | Command::ClearPage { page_id, strokes } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    for stroke in strokes.clone() {
                        page.add_stroke(stroke);
                    }
                }
                for stroke in strokes {
                    self.render_cache
                        .upsert(RenderItem::from_stroke(stroke, false));
                }
                RenderPacket::from_strokes(page_id.clone(), strokes, false, self.bump_revision())
            }
            Command::ReplaceStroke {
                page_id,
                original,
                replacements,
            } => {
                let replacement_ids: Vec<String> = replacements
                    .iter()
                    .map(|stroke| stroke.stroke_id.clone())
                    .collect();
                let mut dirty_rects: Vec<Rect> = replacements
                    .iter()
                    .map(|stroke| stroke.bounding_box)
                    .collect();
                dirty_rects.push(original.bounding_box);
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.remove_strokes_by_ids(&replacement_ids);
                    page.add_stroke(original.clone());
                }
                for id in &replacement_ids {
                    self.render_cache.remove(id);
                }
                self.render_cache
                    .upsert(RenderItem::from_stroke(original, false));
                RenderPacket::replacement(
                    page_id.clone(),
                    replacement_ids,
                    std::slice::from_ref(original),
                    dirty_rects,
                    self.bump_revision(),
                )
            }
            _ => self.empty_current_page_packet(),
        }
    }

    fn apply_redo(&mut self, command: &Command) -> RenderPacket {
        match command {
            Command::Batch { commands } => {
                let mut packet = self.empty_current_page_packet();
                for command in commands {
                    packet = self.apply_redo(command);
                }
                packet
            }
            Command::AddStroke { page_id, stroke } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.add_stroke(stroke.clone());
                }
                self.render_cache
                    .upsert(RenderItem::from_stroke(stroke, false));
                RenderPacket::from_stroke(stroke, false, self.bump_revision())
            }
            Command::DeleteStroke { page_id, strokes }
            | Command::ClearPage { page_id, strokes } => {
                let ids: Vec<String> = strokes
                    .iter()
                    .map(|stroke| stroke.stroke_id.clone())
                    .collect();
                let rects: Vec<Rect> = strokes.iter().map(|stroke| stroke.bounding_box).collect();
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.remove_strokes_by_ids(&ids);
                }
                for id in &ids {
                    self.render_cache.remove(id);
                }
                RenderPacket::deletion(page_id.clone(), ids, rects, self.bump_revision())
            }
            Command::ReplaceStroke {
                page_id,
                original,
                replacements,
            } => {
                let mut dirty_rects = vec![original.bounding_box];
                dirty_rects.extend(replacements.iter().map(|stroke| stroke.bounding_box));
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.replace_stroke(&original.stroke_id, replacements.clone());
                }
                self.render_cache.remove(&original.stroke_id);
                for replacement in replacements {
                    self.render_cache
                        .upsert(RenderItem::from_stroke(replacement, false));
                }
                RenderPacket::replacement(
                    page_id.clone(),
                    vec![original.stroke_id.clone()],
                    replacements,
                    dirty_rects,
                    self.bump_revision(),
                )
            }
            _ => self.empty_current_page_packet(),
        }
    }

    fn to_page_point(&self, event: &InputEvent) -> Point {
        screen_to_page(event.x, event.y, self.viewport)
    }

    fn empty_current_page_packet(&self) -> RenderPacket {
        self.empty_packet(self.current_page_id.clone())
    }

    fn empty_event_packet(&self, event: &InputEvent) -> RenderPacket {
        self.empty_packet(event.page_id.clone())
    }

    fn empty_packet(&self, page_id: impl Into<String>) -> RenderPacket {
        RenderPacket::empty(page_id, self.revision)
    }

    fn accepts_drawing_pointer(event: &InputEvent) -> bool {
        matches!(&event.pointer_type, PointerType::Pen | PointerType::Mouse)
    }

    fn temporary_tool_for_event(event: &InputEvent) -> Option<ToolType> {
        if event.has_stylus_eraser_intent() {
            return Some(ToolType::Eraser);
        }
        None
    }

    fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.saturating_add(1);
        self.revision
    }
}
