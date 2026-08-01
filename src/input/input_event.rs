use serde::{Deserialize, Serialize};

use crate::haptics::NativePointerId;
use crate::tool::tool_type::ToolType;
use crate::transform::viewport::Viewport;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputEventType {
    PointerDown,
    PointerMove,
    PointerUp,
    PointerCancel,
    PointerHover,
    PointerEnter,
    PointerLeave,
    ToolChanged,
    StyleChanged,
    PageChanged,
    ViewportChanged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerType {
    Pen,
    Touch,
    Mouse,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StylusButton {
    Primary,
    Secondary,
    Barrel,
    Eraser,
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EraserMode {
    #[default]
    Partial,
    Stroke,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputEvent {
    pub event_type: InputEventType,
    pub document_id: String,
    pub page_id: String,
    pub pointer_id: u64,
    pub pointer_type: PointerType,
    pub x: f32,
    pub y: f32,
    pub pressure: Option<f32>,
    pub tilt_x: Option<f32>,
    pub tilt_y: Option<f32>,
    pub azimuth: Option<f32>,
    pub altitude: Option<f32>,
    pub twist: Option<f32>,
    pub timestamp: u64,
    pub tool_type: Option<ToolType>,
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub contact_width: Option<f32>,
    pub contact_height: Option<f32>,
    #[serde(default)]
    pub buttons: u32,
    #[serde(default)]
    pub stylus_button: Option<StylusButton>,
    #[serde(default)]
    pub is_eraser_tip: bool,
    #[serde(default)]
    pub allow_touch_drawing: bool,
    #[serde(default)]
    pub eraser_mode: EraserMode,
    #[serde(default)]
    pub temporary_tool_type: Option<ToolType>,
    #[serde(default)]
    pub temporary_tool_width: Option<f32>,
    /// Set by platform shells that throttle preview emission (the Windows
    /// overlay's ~16ms render gate): the engine records the point but skips
    /// building the preview delta, leaving the emitted-point bookkeeping
    /// untouched — so the next unsuppressed move's delta carries every point
    /// since the last packet that actually reached the screen. Writing tools
    /// only; other handlers ignore it.
    #[serde(default)]
    pub suppress_preview: bool,
    pub is_primary: bool,
    /// Offset into the active audio recording (ms since recording start) when
    /// this event happened. Only set while the frontend is recording audio.
    #[serde(default)]
    pub audio_time_ms: Option<u64>,
    /// Id of the audio recording session active when this event happened.
    #[serde(default)]
    pub audio_session_id: Option<String>,
    /// Native platform pointer id (e.g. the Win32 pointer id) attached by the
    /// platform shell for stylus haptics. Distinct from `pointer_id`, which is
    /// the frontend/browser pointer id. Never serialized: it is transient
    /// per-event metadata and must not leak into documents or history.
    #[serde(skip)]
    pub native_pointer_id: Option<NativePointerId>,
}

impl InputEvent {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        event_type: InputEventType,
        document_id: impl Into<String>,
        page_id: impl Into<String>,
        pointer_id: u64,
        pointer_type: PointerType,
        x: f32,
        y: f32,
        timestamp: u64,
    ) -> Self {
        Self {
            event_type,
            document_id: document_id.into(),
            page_id: page_id.into(),
            pointer_id,
            pointer_type,
            x,
            y,
            pressure: None,
            tilt_x: None,
            tilt_y: None,
            azimuth: None,
            altitude: None,
            twist: None,
            timestamp,
            tool_type: None,
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
            contact_width: None,
            contact_height: None,
            buttons: 0,
            stylus_button: None,
            is_eraser_tip: false,
            allow_touch_drawing: false,
            eraser_mode: EraserMode::Partial,
            temporary_tool_type: None,
            temporary_tool_width: None,
            suppress_preview: false,
            is_primary: true,
            audio_time_ms: None,
            audio_session_id: None,
            native_pointer_id: None,
        }
    }

    pub fn viewport(&self) -> Viewport {
        Viewport {
            scale: if self.scale <= 0.0 { 1.0 } else { self.scale },
            offset_x: self.offset_x,
            offset_y: self.offset_y,
        }
    }

    pub fn has_stylus_eraser_intent(&self) -> bool {
        matches!(&self.pointer_type, PointerType::Pen)
            && (self.is_eraser_tip || matches!(&self.stylus_button, Some(StylusButton::Eraser)))
    }
}
