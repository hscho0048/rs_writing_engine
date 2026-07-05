use crate::eraser::eraser_engine::EraserEngine;
use crate::eraser::stroke_splitter::split_stroke_at_eraser_contacts;
use crate::geometry::{Point, Rect};
use crate::history::command::Command;
use crate::history::operation_log::OperationLog;
use crate::history::undo_redo_manager::UndoRedoManager;
use crate::input::hover_state::HoverState;
use crate::input::input_event::{EraserMode, InputEvent, InputEventType, PointerType};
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
use crate::selection::selection_transform::{scale_stroke, translate_stroke};
use crate::storage::deserializer;
use crate::storage::document_data::DocumentData;
use crate::storage::serializer;
use crate::stroke::stroke::{reserve_stroke_sequence_after, Stroke};
use crate::stroke::stroke_builder::StrokeBuilder;
use crate::stroke::stroke_point::StrokePoint;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;
use crate::tool::{
    fountain_pen_tool, highlighter_tool, marker_tool, pen_tool, pencil_tool, text_tool,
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
    active_eraser_positions: std::collections::HashMap<u64, Point>,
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

    /// Mirror of `soft_delete_page`: flips the flag back without moving the
    /// page, so its position among ALL pages — and therefore the physical PDF
    /// page mapping — is preserved. Returns false for unknown ids and for
    /// pages that are not deleted, which makes repeated restores safe.
    pub fn restore_page(&mut self, page_id: &str) -> bool {
        self.current_document
            .pages
            .iter_mut()
            .find(|page| page.page_id == page_id && page.is_deleted)
            .map(|page| {
                page.is_deleted = false;
                true
            })
            .unwrap_or(false)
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

    /// Renders an arbitrary page WITHOUT changing the current page. Use this for
    /// read-only rendering so displaying a page can't silently move navigation
    /// state (unlike `set_current_page`).
    pub fn render_page(&mut self, page_id: &str) -> RenderPacket {
        let Some(page) = self.current_document.get_page(page_id) else {
            // Stamp the empty packet with the REQUESTED page id, not the current
            // page. Rendering is decoupled from selection, so a miss must not leak
            // the current page's identity into another page's render slot.
            return self.empty_packet(page_id.to_string());
        };
        let strokes = page.strokes.clone();
        let revision = self.bump_revision();
        RenderPacket::full_page(page_id.to_string(), &strokes, revision)
    }

    pub fn set_tool(&mut self, tool_type: ToolType) {
        self.current_style = Self::default_style_for_tool(&tool_type);
        self.current_tool = tool_type;
    }

    /// The currently active tool. Used by platform shells that generate
    /// input natively (e.g. the Windows pen overlay) and need the active
    /// tool for platform-neutral haptic waveform selection.
    pub fn current_tool(&self) -> &ToolType {
        &self.current_tool
    }

    fn default_style_for_tool(tool_type: &ToolType) -> StrokeStyle {
        match tool_type {
            ToolType::Pen | ToolType::Ballpoint => pen_tool::default_style(),
            ToolType::FountainPen => fountain_pen_tool::default_style(),
            ToolType::Pencil => pencil_tool::default_style(),
            ToolType::Marker => marker_tool::default_style(),
            ToolType::Highlighter => highlighter_tool::default_style(),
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

    pub fn translate_selection(
        &mut self,
        page_id: &str,
        dx: f32,
        dy: f32,
        timestamp: u64,
    ) -> RenderPacket {
        if !dx.is_finite() || !dy.is_finite() || (dx.abs() < 0.01 && dy.abs() < 0.01) {
            return self.selection_packet_for_page(page_id);
        }

        self.update_selected_strokes(page_id, timestamp, |stroke| {
            translate_stroke(stroke, dx, dy);
        })
    }

    pub fn scale_selection(
        &mut self,
        page_id: &str,
        origin_x: f32,
        origin_y: f32,
        scale_x: f32,
        scale_y: f32,
        timestamp: u64,
    ) -> RenderPacket {
        if !origin_x.is_finite()
            || !origin_y.is_finite()
            || !scale_x.is_finite()
            || !scale_y.is_finite()
        {
            return self.selection_packet_for_page(page_id);
        }

        let scale_x = scale_x.clamp(0.05, 20.0);
        let scale_y = scale_y.clamp(0.05, 20.0);
        if (scale_x - 1.0).abs() < 0.001 && (scale_y - 1.0).abs() < 0.001 {
            return self.selection_packet_for_page(page_id);
        }

        let origin = Point::new(origin_x, origin_y);
        self.update_selected_strokes(page_id, timestamp, |stroke| {
            scale_stroke(stroke, origin, scale_x, scale_y);
        })
    }

    pub fn set_selection_color(
        &mut self,
        page_id: &str,
        color: String,
        timestamp: u64,
    ) -> RenderPacket {
        let color = color.trim().to_string();
        if color.is_empty() {
            return self.selection_packet_for_page(page_id);
        }

        self.update_selected_strokes(page_id, timestamp, |stroke| {
            stroke.style.color = color.clone();
        })
    }

    pub fn clear_selection(&mut self, page_id: &str) -> RenderPacket {
        if let Some(page) = self.current_document.get_page_mut(page_id) {
            page.selected_stroke_ids.clear();
        }
        RenderPacket::selection(
            page_id.to_string(),
            Vec::new(),
            Vec::new(),
            self.bump_revision(),
        )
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

        if let Some(tool_type) = event
            .tool_type
            .clone()
            .filter(|tool_type| tool_type != &self.current_tool)
        {
            self.set_tool(tool_type);
        }

        let base_tool = self.current_tool.clone();
        let base_style = self.current_style.clone();
        let temporary_tool = Self::temporary_tool_for_event(&event);
        if let Some(tool_type) = temporary_tool.clone() {
            self.set_tool(tool_type);
            self.apply_temporary_style_overrides(&event);
        }

        let packet = match &event.event_type {
            InputEventType::PointerHover => self.handle_hover(event),
            InputEventType::PointerLeave | InputEventType::PointerCancel => {
                self.hover_state.clear();
                self.active_stroke_builder = None;
                self.active_eraser_positions.remove(&event.pointer_id);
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
                )
                .with_audio_metadata(event.audio_session_id.clone(), event.audio_time_ms);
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
            InputEventType::PointerDown | InputEventType::PointerMove | InputEventType::PointerUp
        ) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let eraser = EraserEngine {
            radius: (self.current_style.width.max(12.0)) / 2.0,
        };
        let eraser_centers = self.eraser_centers_for_event(&event, page_point, eraser.radius);
        if eraser_centers.is_empty() {
            return self.empty_event_packet(&event);
        }
        let Some(page) = self.current_document.get_page(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        let hit_strokes: Vec<Stroke> = eraser
            .hit_strokes_along_path(page, &eraser_centers)
            .into_iter()
            .cloned()
            .collect();
        if hit_strokes.is_empty() {
            return self.empty_event_packet(&event);
        }

        if matches!(event.eraser_mode, EraserMode::Stroke) {
            return self.handle_stroke_eraser_event(event, hit_strokes);
        }

        let mut deleted_ids = Vec::new();
        let mut dirty_rects = Vec::new();
        let mut replacement_strokes = Vec::new();
        let mut commands = Vec::new();

        for original in hit_strokes {
            let erase_radius = eraser.radius + original.style.width * 0.5;
            let Some(replacements) =
                split_stroke_at_eraser_contacts(&original, &eraser_centers, erase_radius)
            else {
                continue;
            };
            deleted_ids.push(original.stroke_id.clone());
            dirty_rects.push(original.bounding_box);
            replacement_strokes.extend(replacements.clone());
            commands.push(Command::ReplaceStroke {
                page_id: event.page_id.clone(),
                original,
                replacements,
            });
        }

        if commands.is_empty() {
            return self.empty_event_packet(&event);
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

    fn handle_stroke_eraser_event(
        &mut self,
        event: InputEvent,
        hit_strokes: Vec<Stroke>,
    ) -> RenderPacket {
        if hit_strokes.is_empty() {
            return self.empty_event_packet(&event);
        }

        let deleted_ids: Vec<String> = hit_strokes
            .iter()
            .map(|stroke| stroke.stroke_id.clone())
            .collect();
        let dirty_rects: Vec<Rect> = hit_strokes
            .iter()
            .map(|stroke| stroke.bounding_box)
            .collect();

        let Some(page_mut) = self.current_document.get_page_mut(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        // Record each stroke's current index before removal so undo can restore z-order.
        let indices: Vec<usize> = deleted_ids
            .iter()
            .map(|id| {
                page_mut
                    .strokes
                    .iter()
                    .position(|stroke| &stroke.stroke_id == id)
                    .unwrap_or(usize::MAX)
            })
            .collect();
        page_mut.remove_strokes_by_ids(&deleted_ids);
        for stroke_id in &deleted_ids {
            self.render_cache.remove(stroke_id);
        }

        let command = Command::DeleteStroke {
            page_id: event.page_id.clone(),
            strokes: hit_strokes,
            indices,
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, event.timestamp);

        RenderPacket::deletion(
            event.page_id,
            deleted_ids,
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
                )
                .with_audio_metadata(event.audio_session_id.clone(), event.audio_time_ms);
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
        .with_audio_metadata(event.audio_session_id.clone(), event.audio_time_ms)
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

    fn update_selected_strokes<F>(
        &mut self,
        page_id: &str,
        timestamp: u64,
        mut update: F,
    ) -> RenderPacket
    where
        F: FnMut(&mut Stroke),
    {
        let Some(selected_stroke_ids) = self
            .current_document
            .get_page(page_id)
            .map(|page| page.selected_stroke_ids.clone())
        else {
            return self.empty_packet(page_id.to_string());
        };

        if selected_stroke_ids.is_empty() {
            return self.selection_packet_for_page(page_id);
        }

        let mut dirty_rects = Vec::new();
        let mut updates = Vec::new();

        if let Some(page) = self.current_document.get_page_mut(page_id) {
            for stroke in &mut page.strokes {
                if !selected_stroke_ids
                    .iter()
                    .any(|stroke_id| stroke_id == &stroke.stroke_id)
                {
                    continue;
                }

                let before = stroke.clone();
                update(stroke);
                stroke.updated_at = timestamp;
                if *stroke == before {
                    continue;
                }

                dirty_rects.push(before.bounding_box);
                dirty_rects.push(stroke.bounding_box);
                updates.push((before, stroke.clone()));
            }
        }

        if updates.is_empty() {
            return self.selection_packet_for_page(page_id);
        }

        let updated_strokes: Vec<Stroke> = updates.iter().map(|(_, after)| after.clone()).collect();

        for stroke in &updated_strokes {
            self.render_cache
                .upsert(RenderItem::from_stroke(stroke, false));
        }

        let mut commands: Vec<Command> = updates
            .into_iter()
            .map(|(before, after)| Command::UpdateStroke {
                page_id: page_id.to_string(),
                before,
                after,
            })
            .collect();
        let command = if commands.len() == 1 {
            commands.remove(0)
        } else {
            Command::Batch { commands }
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, timestamp);

        RenderPacket::updates(
            page_id.to_string(),
            &updated_strokes,
            dirty_rects,
            selected_stroke_ids,
            self.bump_revision(),
        )
    }

    fn selection_packet_for_page(&mut self, page_id: &str) -> RenderPacket {
        let selected_stroke_ids = self
            .current_document
            .get_page(page_id)
            .map(|page| page.selected_stroke_ids.clone())
            .unwrap_or_default();
        RenderPacket::selection(
            page_id.to_string(),
            selected_stroke_ids,
            Vec::new(),
            self.bump_revision(),
        )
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
                    let next_packet = self.apply_undo(command);
                    Self::merge_render_packet(&mut packet, next_packet);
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
            Command::DeleteStroke {
                page_id,
                strokes,
                indices,
            }
            | Command::ClearPage {
                page_id,
                strokes,
                indices,
            } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    // Restore each stroke at its original index (ascending) so the
                    // z-order matches the pre-delete state instead of jumping to the top.
                    let mut restorable: Vec<(usize, Stroke)> = strokes
                        .iter()
                        .enumerate()
                        .map(|(i, stroke)| {
                            (
                                indices.get(i).copied().unwrap_or(usize::MAX),
                                stroke.clone(),
                            )
                        })
                        .collect();
                    restorable.sort_by_key(|(index, _)| *index);
                    for (index, stroke) in restorable {
                        page.insert_stroke_at(index, stroke);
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
                    // Restore the original at the position the replacements occupied,
                    // preserving z-order (forward replace_stroke inserts there too).
                    let insert_at = page
                        .strokes
                        .iter()
                        .position(|stroke| replacement_ids.contains(&stroke.stroke_id));
                    page.remove_strokes_by_ids(&replacement_ids);
                    match insert_at {
                        Some(index) => page.insert_stroke_at(index, original.clone()),
                        None => page.add_stroke(original.clone()),
                    }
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
            Command::UpdateStroke {
                page_id,
                before,
                after,
            } => {
                let selected_stroke_ids =
                    if let Some(page) = self.current_document.get_page_mut(page_id) {
                        page.replace_stroke(&after.stroke_id, vec![before.clone()]);
                        page.selected_stroke_ids.clone()
                    } else {
                        Vec::new()
                    };
                self.render_cache.remove(&after.stroke_id);
                self.render_cache
                    .upsert(RenderItem::from_stroke(before, false));
                RenderPacket::updates(
                    page_id.clone(),
                    std::slice::from_ref(before),
                    vec![after.bounding_box, before.bounding_box],
                    selected_stroke_ids,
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
                    let next_packet = self.apply_redo(command);
                    Self::merge_render_packet(&mut packet, next_packet);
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
            Command::DeleteStroke {
                page_id, strokes, ..
            }
            | Command::ClearPage {
                page_id, strokes, ..
            } => {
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
            Command::UpdateStroke {
                page_id,
                before,
                after,
            } => {
                let selected_stroke_ids =
                    if let Some(page) = self.current_document.get_page_mut(page_id) {
                        page.replace_stroke(&before.stroke_id, vec![after.clone()]);
                        page.selected_stroke_ids.clone()
                    } else {
                        Vec::new()
                    };
                self.render_cache.remove(&before.stroke_id);
                self.render_cache
                    .upsert(RenderItem::from_stroke(after, false));
                RenderPacket::updates(
                    page_id.clone(),
                    std::slice::from_ref(after),
                    vec![before.bounding_box, after.bounding_box],
                    selected_stroke_ids,
                    self.bump_revision(),
                )
            }
            _ => self.empty_current_page_packet(),
        }
    }

    fn merge_render_packet(target: &mut RenderPacket, packet: RenderPacket) {
        if packet.full_redraw {
            *target = packet;
            return;
        }

        target.page_id = packet.page_id;
        target.render_items.extend(packet.render_items);
        target.dirty_regions.extend(packet.dirty_regions);
        target.deleted_stroke_ids.extend(packet.deleted_stroke_ids);
        if !packet.selected_stroke_ids.is_empty() {
            target.selected_stroke_ids = packet.selected_stroke_ids;
        }
        target.full_redraw = target.full_redraw || packet.full_redraw;
        target.revision = packet.revision;
    }

    fn to_page_point(&self, event: &InputEvent) -> Point {
        screen_to_page(event.x, event.y, self.viewport)
    }

    fn eraser_centers_for_event(
        &mut self,
        event: &InputEvent,
        page_point: Point,
        radius: f32,
    ) -> Vec<Point> {
        match &event.event_type {
            InputEventType::PointerDown => {
                self.active_eraser_positions
                    .insert(event.pointer_id, page_point);
                vec![page_point]
            }
            InputEventType::PointerMove | InputEventType::PointerUp => {
                let centers = if let Some(previous) =
                    self.active_eraser_positions.get(&event.pointer_id).copied()
                {
                    sample_eraser_path(previous, page_point, radius)
                } else {
                    vec![page_point]
                };

                if matches!(&event.event_type, InputEventType::PointerUp) {
                    self.active_eraser_positions.remove(&event.pointer_id);
                } else {
                    self.active_eraser_positions
                        .insert(event.pointer_id, page_point);
                }
                centers
            }
            _ => Vec::new(),
        }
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
            || (matches!(&event.pointer_type, PointerType::Touch) && event.allow_touch_drawing)
    }

    fn temporary_tool_for_event(event: &InputEvent) -> Option<ToolType> {
        if let Some(tool_type) = event.temporary_tool_type.clone() {
            return Some(tool_type);
        }
        if event.has_stylus_eraser_intent() {
            return Some(ToolType::Eraser);
        }
        None
    }

    fn apply_temporary_style_overrides(&mut self, event: &InputEvent) {
        if let Some(width) = event.temporary_tool_width {
            self.current_style.width = width.max(0.1);
        }
    }

    fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.saturating_add(1);
        self.revision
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

fn sample_eraser_path(start: Point, end: Point, radius: f32) -> Vec<Point> {
    let distance = start.distance_to(end);
    if !distance.is_finite() || distance <= f32::EPSILON {
        return vec![end];
    }

    let step = (radius * 0.6).max(2.0);
    // Clamp the sample count so degenerate/garbage coordinates (huge distance or
    // tiny scale) can't drive an unbounded allocation.
    let steps = ((distance / step).ceil().max(1.0) as usize).min(4096);
    (1..=steps)
        .map(|index| {
            let t = index as f32 / steps as f32;
            Point::new(
                start.x + (end.x - start.x) * t,
                start.y + (end.y - start.y) * t,
            )
        })
        .collect()
}
