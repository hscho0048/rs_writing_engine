use crate::geometry::Point;
use crate::history::operation_log::OperationLog;
use crate::history::undo_redo_manager::UndoRedoManager;
use crate::input::hover_state::HoverState;
use crate::input::pointer_state::PointerState;
use crate::render::render_cache::RenderCache;
use crate::search::search_index::SearchIndex;
use crate::storage::document_data::DocumentData;
use crate::stroke::stroke_builder::StrokeBuilder;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;
use crate::transform::viewport::Viewport;

mod constructors;
mod drawing_tool_handlers;
mod eraser_handlers;
mod page_ops;
mod pointer_handlers;
mod selection_helpers;
mod stroke_mutations;
mod tool_selection;
mod undo_redo;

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
