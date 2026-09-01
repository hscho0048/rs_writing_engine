use super::constructors::PDF_TEXT_BLOCK_ID;
use super::WritingEngine;
use crate::geometry::Point;
use crate::input::input_event::{InputEvent, InputEventType, PointerType};
use crate::input::touch_blocker::{InputDisposition, TouchBlocker};
use crate::pdf::pdf_export_model::PdfExportOptions;
use crate::pdf::pdf_writer::{export_document_to_pdf, PdfExportError};
use crate::render::render_packet::RenderPacket;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::{SearchIndex, SearchQuery, SearchResult};
use crate::storage::{deserializer, serializer};
use crate::stroke::stroke_builder::StrokeBuilder;
use crate::stroke::stroke_point::StrokePoint;
use crate::tool::tool_type::ToolType;
use crate::transform::coordinate_mapper::screen_to_page;

impl WritingEngine {
    pub(super) fn to_page_point(&self, event: &InputEvent) -> Point {
        screen_to_page(event.x, event.y, self.viewport)
    }

    pub(super) fn empty_event_packet(&self, event: &InputEvent) -> RenderPacket {
        self.empty_packet(event.page_id.clone())
    }

    pub(super) fn accepts_drawing_pointer(event: &InputEvent) -> bool {
        matches!(&event.pointer_type, PointerType::Pen | PointerType::Mouse)
            || (matches!(&event.pointer_type, PointerType::Touch) && event.allow_touch_drawing)
    }

    pub(super) fn temporary_tool_for_event(event: &InputEvent) -> Option<ToolType> {
        if let Some(tool_type) = event.temporary_tool_type.clone() {
            return Some(tool_type);
        }
        if event.has_stylus_eraser_intent() {
            return Some(ToolType::Eraser);
        }
        None
    }

    pub(super) fn apply_temporary_style_overrides(&mut self, event: &InputEvent) {
        if let Some(width) = event.temporary_tool_width {
            self.current_style.width = width.max(0.1);
        }
    }

    pub fn handle_pointer_event(&mut self, event: InputEvent) -> RenderPacket {
        self.viewport = event.viewport();
        if !event.page_id.is_empty() {
            self.current_page_id = event.page_id.clone();
        }

        let disposition = TouchBlocker::classify(
            &event,
            &self.pointer_state,
            self.is_gesture_mode,
            self.palm_rejection_ms,
        );

        self.pointer_state.update(&event);

        if !matches!(disposition, InputDisposition::Draw) {
            return self.empty_event_packet(&event);
        }

        // v2-3: the tool is NOT read off the event. It used to be — every event
        // carried `tool_type` and this synced from it — and because `set_tool`
        // resets the style to that tool's defaults, the sync silently discarded
        // whatever style the host had pushed. That is what forced the host to
        // re-send the style before every single pen-down. The engine now holds
        // the canonical tool+style, changed only through `set_tool` /
        // `set_style` (the shell's `writing_engine_set_tool_style` does both
        // atomically). `event.tool_type` survives as informational metadata for
        // haptics and diagnostics; `event.temporary_tool_type` below is a
        // different field and is still authoritative, because a stylus-button
        // remap is per-event by nature.
        let base_tool = self.current_tool.clone();
        let base_style = self.current_style.clone();
        let temporary_tool = Self::temporary_tool_for_event(&event);
        if let Some(tool_type) = temporary_tool.clone() {
            self.set_tool(tool_type);
            self.apply_temporary_style_overrides(&event);
        }

        let packet = match &event.event_type {
            // Hover produces no feedback engine-side (any hover cursor is the
            // shell's job); acknowledge with an empty packet.
            InputEventType::PointerHover => self.empty_event_packet(&event),
            InputEventType::PointerLeave | InputEventType::PointerCancel => {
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
        self.mirror_search_index_into_document();
    }

    pub fn apply_ocr_results(&mut self, results: impl IntoIterator<Item = OcrResult>) {
        self.search_index.apply_ocr_results(results);
        self.mirror_search_index_into_document();
    }

    /// The saved document is the only thing that reaches disk, so every OCR write
    /// mirrors the live index into it. Done here rather than at save time so the
    /// document is always the current truth, whoever serializes it.
    fn mirror_search_index_into_document(&mut self) {
        // `pdf_text` entries are re-derived from `page.pdf_text` on every load, so
        // persisting them would store the PDF text twice and let the stale copy
        // shadow a later edit to the page's own text.
        self.current_document.search_blocks = self
            .search_index
            .entries
            .iter()
            .filter(|entry| entry.block_id != PDF_TEXT_BLOCK_ID)
            .cloned()
            .collect();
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
                builder.mark_preview_emitted();
                self.active_stroke_builder = Some(builder);
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerMove => {
                let Some(builder) = self.active_stroke_builder.as_mut() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                if event.suppress_preview {
                    // The shell won't render this frame: record the point but
                    // leave the preview bookkeeping untouched so nothing the
                    // screen never saw is marked as emitted.
                    return self.empty_event_packet(&event);
                }
                let Some(preview_delta) = builder.build_preview_delta() else {
                    return self.empty_event_packet(&event);
                };
                let start_index = builder
                    .preview_emitted_point_count()
                    .saturating_sub(preview_delta.points.len());
                RenderPacket::from_stroke_segment(
                    &preview_delta,
                    start_index,
                    true,
                    self.bump_revision(),
                )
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
}
