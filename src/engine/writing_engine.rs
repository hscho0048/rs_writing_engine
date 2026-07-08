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
use crate::stroke::stroke::{next_stroke_id, reserve_stroke_sequence_after, Stroke};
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

include!("writing_engine/constructors.rs");
include!("writing_engine/page_ops.rs");
include!("writing_engine/tool_selection.rs");
include!("writing_engine/pointer_handlers.rs");
include!("writing_engine/selection_helpers.rs");
include!("writing_engine/undo_redo.rs");
include!("writing_engine/helpers.rs");

include!("writing_engine/free_helpers.rs");
