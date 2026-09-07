use std::collections::HashSet;

use writing_engine::geometry::Rect;
use writing_engine::history::command::Command;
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

/// v2-3: naming a tool on an event no longer switches the engine's tool — the
/// engine holds it as canonical state. These tests therefore do what the host
/// now does: select the tool through the canonical API, then dispatch. Sending
/// a `tool_event` through `handle_pointer_event` directly (as
/// `an_event_cannot_change_the_engines_tool` does) is the way to assert the
/// engine ignores it.
trait SendToolEvent {
    fn send(&mut self, event: InputEvent) -> writing_engine::RenderPacket;
}

impl SendToolEvent for WritingEngine {
    fn send(&mut self, event: InputEvent) -> writing_engine::RenderPacket {
        if let Some(tool_type) = event
            .tool_type
            .clone()
            .filter(|tool_type| tool_type != self.current_tool())
        {
            self.set_tool(tool_type);
        }
        self.handle_pointer_event(event)
    }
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

#[test]
fn suppressed_preview_moves_are_recovered_by_the_next_emitted_delta() {
    // A platform shell may throttle preview emission (suppress_preview=true for
    // moves it will not render). Those points must still land in the stroke AND
    // reappear in the next unsuppressed delta — never silently vanish from the
    // wet preview until commit.
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    engine.set_tool(ToolType::Ballpoint);
    engine.handle_pointer_event(event(InputEventType::PointerDown, PointerType::Pen, 10.0, 10.0, 0));

    for (index, x) in [20.0f32, 30.0, 40.0].iter().enumerate() {
        let mut move_event = event(
            InputEventType::PointerMove,
            PointerType::Pen,
            *x,
            10.0,
            (index as u64 + 1) * 8,
        );
        move_event.suppress_preview = true;
        let packet = engine.handle_pointer_event(move_event);
        assert!(
            packet.render_items.is_empty(),
            "suppressed move must not build a preview delta"
        );
    }

    let packet = engine.handle_pointer_event(event(
        InputEventType::PointerMove,
        PointerType::Pen,
        50.0,
        10.0,
        40,
    ));
    let item = &packet.render_items[0];
    // Down emitted point #1; the next emitted delta must carry the three
    // suppressed points plus the new one, starting right after the down point.
    assert_eq!(item.points_start, Some(1));
    assert_eq!(item.render_points.len(), 4);

    let commit = engine.handle_pointer_event(event(
        InputEventType::PointerUp,
        PointerType::Pen,
        60.0,
        10.0,
        48,
    ));
    assert_eq!(commit.render_items[0].render_points.len(), 6);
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
#[path = "engine_smoke/page_editing.rs"]
mod page_editing;
#[path = "engine_smoke/pointer.rs"]
mod pointer;
#[path = "engine_smoke/stroke_latch.rs"]
mod stroke_latch;
#[path = "engine_smoke/workspace_errors.rs"]
mod workspace_errors;
