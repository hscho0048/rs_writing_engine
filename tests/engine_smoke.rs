use std::collections::HashSet;

use writing_engine::geometry::Rect;
use writing_engine::history::command::Command;
use writing_engine::history::operation_log::OperationLog;
use writing_engine::input::pointer_state::PointerState;
use writing_engine::input::touch_blocker::{InputDisposition, TouchBlocker};
use writing_engine::render::render_layer::RenderLayerKind;
use writing_engine::stroke::stroke::Stroke;
use writing_engine::stroke::stroke_point::StrokePoint;
use writing_engine::{
    AudioRecording, DocumentData, EraserMode, InputEvent, InputEventType, OcrResult,
    PageViewRequest, PdfExportOptions, PointerType, StrokeStyle, StylusButton, ToolType,
    WorkspaceEngine, WritingEngine,
};

fn event(
    event_type: InputEventType,
    pointer_type: PointerType,
    x: f32,
    y: f32,
    timestamp: u64,
) -> InputEvent {
    InputEvent::new(
        event_type,
        "document_001",
        "page_001",
        1,
        pointer_type,
        x,
        y,
        timestamp,
    )
}

fn tool_event(
    event_type: InputEventType,
    tool_type: ToolType,
    pointer_id: u64,
    x: f32,
    y: f32,
    timestamp: u64,
) -> InputEvent {
    let mut event = InputEvent::new(
        event_type,
        "document_001",
        "page_001",
        pointer_id,
        PointerType::Pen,
        x,
        y,
        timestamp,
    );
    event.tool_type = Some(tool_type);
    event
}

fn pressure_event(
    event_type: InputEventType,
    pressure: f32,
    pointer_id: u64,
    x: f32,
    y: f32,
    timestamp: u64,
) -> InputEvent {
    let mut event = tool_event(event_type, ToolType::Pen, pointer_id, x, y, timestamp);
    event.pressure = Some(pressure);
    event.tilt_x = Some(25.0);
    event.tilt_y = Some(8.0);
    event
}

#[allow(clippy::too_many_arguments)]
fn styled_tool_event(
    event_type: InputEventType,
    tool_type: ToolType,
    pressure: f32,
    tilt_x: f32,
    tilt_y: f32,
    pointer_id: u64,
    x: f32,
    y: f32,
    timestamp: u64,
) -> InputEvent {
    let mut event = tool_event(event_type, tool_type, pointer_id, x, y, timestamp);
    event.pressure = Some(pressure);
    event.tilt_x = Some(tilt_x);
    event.tilt_y = Some(tilt_y);
    event
}

#[path = "engine_smoke/audio.rs"]
mod audio;
#[path = "engine_smoke/document_pages.rs"]
mod document_pages;
#[path = "engine_smoke/eraser.rs"]
mod eraser;
#[path = "engine_smoke/lasso.rs"]
mod lasso;
#[path = "engine_smoke/page_reordering.rs"]
mod page_reordering;
#[path = "engine_smoke/pointer.rs"]
mod pointer;
#[path = "engine_smoke/workspace_errors.rs"]
mod workspace_errors;
