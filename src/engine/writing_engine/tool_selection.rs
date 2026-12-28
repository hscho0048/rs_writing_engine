use super::WritingEngine;
use crate::geometry::{clamp_dimension, clamp_ratio};
use crate::stroke::stroke_style::{BlendMode, StrokeStyle};
use crate::tool::tool_type::ToolType;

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
            ToolType::Pen | ToolType::Ballpoint => StrokeStyle::pen("#000000", 2.0),
            ToolType::FountainPen => StrokeStyle {
                pressure_enabled: true,
                tilt_enabled: true,
                smoothing_level: 0.20,
                ..StrokeStyle::pen("#111111", 5.0)
            },
            ToolType::Pencil => StrokeStyle {
                opacity: 0.96,
                blend_mode: BlendMode::Multiply,
                pressure_enabled: true,
                tilt_enabled: true,
                smoothing_level: 0.12,
                ..StrokeStyle::pen("#3f403d", 3.0)
            },
            ToolType::Highlighter => StrokeStyle::highlighter("#FFF176", 18.0),
            ToolType::Eraser => StrokeStyle {
                pressure_enabled: false,
                smoothing_level: 0.0,
                ..StrokeStyle::pen("#FFFFFF", 24.0)
            },
            ToolType::Lasso => StrokeStyle::pen("#22685F", 2.0),
            ToolType::Shape => StrokeStyle::pen("#1D4ED8", 4.0),
            // Width is the default font size.
            ToolType::Text => StrokeStyle::pen("#000000", 16.0),
        }
    }

    /// Push the style new strokes are drawn with. The numeric fields are clamped
    /// because they arrive over IPC as host floats: a non-finite width would
    /// reach the ink path through every per-point width and through the stroke's
    /// bounding box, where it is a hang rather than a wide stroke.
    ///
    /// A style pushed while a stroke is in flight applies to the NEXT stroke;
    /// the one being drawn keeps what it started with (see `ActiveStroke`).
    pub fn set_style(&mut self, style: StrokeStyle) {
        let style = Self::clamped_style(style);
        self.tool_styles
            .insert(self.current_tool.clone(), style.clone());
        self.current_style = style;
    }

    /// Store a tool's style without switching to it. A host that opens a note
    /// pushes the previous tool's style here, so a pen button mapped to
    /// "previous tool" writes with it.
    pub fn remember_tool_style(&mut self, tool_type: ToolType, style: StrokeStyle) {
        self.tool_styles.insert(tool_type, Self::clamped_style(style));
    }

    fn clamped_style(mut style: StrokeStyle) -> StrokeStyle {
        style.width = clamp_dimension(style.width, StrokeStyle::default().width).max(0.1);
        style.opacity = clamp_ratio(style.opacity, 0.0, 1.0, 1.0);
        style.smoothing_level = clamp_ratio(style.smoothing_level, 0.0, 1.0, 0.0);
        style.pressure_sensitivity = clamp_ratio(style.pressure_sensitivity, 0.0, 3.0, 1.0);
        style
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

    /// The power a pen's pressure is raised to before it is stored, so that pens with
    /// different scales write alike. Per device, so the host owns the value; a push
    /// during a stroke applies to the next one. 1 leaves the pressure as reported.
    pub fn set_pressure_exponent(&mut self, exponent: f32) {
        self.pressure_exponent = clamp_ratio(exponent, 0.1, 4.0, 1.0);
    }
}
