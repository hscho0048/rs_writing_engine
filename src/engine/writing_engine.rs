use crate::geometry::Point;
use crate::history::undo_redo_manager::UndoRedoManager;
use crate::input::input_event::EraserMode;
use crate::input::pointer_state::PointerState;
use crate::search::search_index::SearchIndex;
use crate::shape::hold_snap::HoldSnap;
use crate::storage::document_data::DocumentData;
use crate::stroke::stroke_builder::StrokeBuilder;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;
use crate::transform::viewport::Viewport;

mod constructors;
mod drawing_tool_handlers;
mod handwriting_ops;
mod eraser_handlers;
mod image_ops;
mod page_ops;
mod pointer_handlers;
mod search_ops;
mod selection_helpers;
mod selection_ops;
mod stroke_mutations;
mod tool_selection;
mod undo_redo;

pub use handwriting_ops::{HandwritingLine, HANDWRITING_LINE_PREFIX};
pub use stroke_mutations::TextConversion;

/// The tool and style a stroke started with, held for that stroke's lifetime.
///
/// The engine dispatches each pointer event to a tool handler, but the state a
/// stroke is being built in (`active_stroke_builder`, `active_eraser_positions`)
/// belongs to whichever tool was current at pen-down. Resolving the tool per
/// event instead let two things re-route a stroke already in flight: a stylus
/// barrel button pressed mid-stroke (the hosts send `temporary_tool_type` on
/// every event of the affected stroke, not just the first), and a `set_tool` /
/// `set_tool_style` push while the pen is down — the common two-handed gesture
/// of resting the pen on the page and tapping the toolbar with the other hand.
/// Either one erased committed ink under the tip, or silently dropped the wet
/// stroke, depending on which tool it landed on.
///
/// So the tool is latched at pen-down and owns every event until pointer
/// up/cancel/leave. The host stays free to call `set_tool` whenever it likes —
/// that is the v2-3 contract — the change simply applies to the NEXT stroke.
#[derive(Clone, Debug)]
pub(super) struct ActiveStroke {
    pub(super) tool: ToolType,
    pub(super) style: StrokeStyle,
    /// Latched for the same reason the tool is: a host sets `eraser_mode` from
    /// the same per-event mapping that sets `temporary_tool_type`, so releasing
    /// the barrel button halfway through a wipe used to switch it from
    /// whole-stroke to partial mid-gesture.
    pub(super) eraser_mode: EraserMode,
    /// The pointer that started the stroke and the only one that can move or
    /// end it. See `handle_pointer_event`.
    pub(super) pointer_id: u64,
    /// `WritingEngine::set_pressure_exponent` as it was at pen-down.
    pub(super) pressure_exponent: f32,
}

#[derive(Debug)]
pub struct WritingEngine {
    current_document: DocumentData,
    current_page_id: String,
    current_tool: ToolType,
    current_style: StrokeStyle,
    /// The last style pushed for each tool, so a temporary switch back to the
    /// previous tool (stylus button) writes with the user's look.
    tool_styles: std::collections::HashMap<ToolType, StrokeStyle>,
    /// Tool+style latched for the stroke in flight; `None` between strokes.
    /// See [`ActiveStroke`].
    active_stroke: Option<ActiveStroke>,
    active_stroke_builder: Option<StrokeBuilder>,
    active_eraser_positions: std::collections::HashMap<u64, Point>,
    undo_redo_manager: UndoRedoManager,
    viewport: Viewport,
    search_index: SearchIndex,
    pointer_state: PointerState,
    revision: u64,
    /// Host input preference, pushed once (v2-3). See `TouchBlocker::classify`.
    palm_rejection_ms: u32,
    /// Scribble-to-erase toggle (default on). See `eraser::scribble` and
    /// `handle_writing_event`'s PointerUp branch.
    scribble_erase_enabled: bool,
    /// Hold-at-stroke-end snap-to-shape delay (default 400; 0 disables), and
    /// the per-stroke tracker reset at pen-down. See `shape::hold_snap`.
    hold_snap_ms: u64,
    hold_snap: HoldSnap,
    /// See `set_pressure_exponent` (default 1: pressure as the pen reports it).
    pressure_exponent: f32,
}
