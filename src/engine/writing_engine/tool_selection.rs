use super::WritingEngine;
use crate::geometry::{clamp_dimension, clamp_ratio};
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;
use crate::tool::{fountain_pen_tool, highlighter_tool, pen_tool, pencil_tool, text_tool};

impl WritingEngine {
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

    /// The single source of tool style presets: platform shells (Tauri's
    /// `style_for_tool`) build on this instead of keeping their own table.
    pub fn default_style_for_tool(tool_type: &ToolType) -> StrokeStyle {
        match tool_type {
            ToolType::Pen | ToolType::Ballpoint => pen_tool::default_style(),
            ToolType::FountainPen => fountain_pen_tool::default_style(),
            ToolType::Pencil => pencil_tool::default_style(),
            ToolType::Highlighter => highlighter_tool::default_style(),
            ToolType::Eraser => StrokeStyle {
                pressure_enabled: false,
                smoothing_level: 0.0,
                ..StrokeStyle::pen("#FFFFFF", 24.0)
            },
            ToolType::Lasso => StrokeStyle::pen("#22685F", 2.0),
            ToolType::Shape => StrokeStyle::pen("#1D4ED8", 4.0),
            ToolType::Text => {
                let options = text_tool::TextToolOptions::default();
                StrokeStyle::pen(options.default_color, options.default_font_size)
            }
        }
    }

    /// Push the style new strokes are drawn with. The numeric fields are clamped
    /// because they arrive over IPC as host floats: a non-finite width would
    /// reach the ink path through every per-point width and through the stroke's
    /// bounding box, where it is a hang rather than a wide stroke.
    ///
    /// A style pushed while a stroke is in flight applies to the NEXT stroke;
    /// the one being drawn keeps what it started with (see `ActiveStroke`).
    pub fn set_style(&mut self, mut style: StrokeStyle) {
        style.width = clamp_dimension(style.width, StrokeStyle::default().width).max(0.1);
        style.opacity = clamp_ratio(style.opacity, 0.0, 1.0, 1.0);
        style.smoothing_level = clamp_ratio(style.smoothing_level, 0.0, 1.0, 0.0);
        style.pressure_sensitivity = clamp_ratio(style.pressure_sensitivity, 0.0, 3.0, 1.0);
        self.current_style = style;
    }

    pub fn set_gesture_mode(&mut self, enabled: bool) {
        self.is_gesture_mode = enabled;
    }

    /// Window after a pen lift during which a lone touch is rejected as palm.
    /// A per-device host preference, so the host owns the VALUE — but the engine
    /// owns applying it, because it is the side that sees a timestamp on every
    /// event. Pushed on change, never per event. 0 disables the gate.
    pub fn set_palm_rejection_ms(&mut self, milliseconds: u32) {
        self.palm_rejection_ms = milliseconds;
    }

    pub fn palm_rejection_ms(&self) -> u32 {
        self.palm_rejection_ms
    }

    /// Toggle scribble-to-erase (default on). A host preference, pushed once
    /// on change — see `eraser::scribble` and `handle_writing_event`'s
    /// PointerUp branch.
    pub fn set_scribble_erase_enabled(&mut self, enabled: bool) {
        self.scribble_erase_enabled = enabled;
    }

    /// Hold-at-stroke-end snap-to-shape delay in ms (default 400; 0 disables).
    /// A host preference, pushed once on change — see `shape::hold_snap`.
    pub fn set_hold_snap_ms(&mut self, milliseconds: u64) {
        self.hold_snap_ms = milliseconds;
    }
}
