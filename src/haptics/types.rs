use crate::input::input_event::{InputEvent, InputEventType, PointerType};
use crate::tool::tool_type::ToolType;

/// Native platform pointer id (on Windows: the Win32 pointer id used by
/// `PenDevice::GetFromPointerId`). This is NOT the browser `PointerEvent.pointerId`;
/// WebView/browser pointer ids are remapped by the renderer and must never be
/// passed to platform haptics APIs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NativePointerId(pub u32);

/// Tools that can drive continuous inking feedback. Editing tools without a
/// tactile ink metaphor (lasso, shape, text) intentionally have no variant:
/// they map to `None` and produce no continuous feedback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HapticTool {
    Pen,
    Pencil,
    Highlighter,
    Eraser,
}

impl HapticTool {
    pub fn from_tool_type(tool: &ToolType) -> Option<HapticTool> {
        match tool {
            ToolType::Pen | ToolType::Ballpoint | ToolType::FountainPen => Some(HapticTool::Pen),
            ToolType::Pencil => Some(HapticTool::Pencil),
            ToolType::Highlighter => Some(HapticTool::Highlighter),
            ToolType::Eraser => Some(HapticTool::Eraser),
            ToolType::Lasso | ToolType::Shape | ToolType::Text => None,
        }
    }
}

/// Short interaction pulses for UI actions (tool select, undo, save, ...).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HapticEvent {
    ToolSelect,
    Click,
    Success,
    Error,
    ShapeSnap,
    UndoComplete,
    RedoComplete,
    SaveSuccess,
    SaveError,
    InvalidAction,
}

impl HapticEvent {
    pub fn waveform(self) -> HapticWaveform {
        match self {
            HapticEvent::ToolSelect | HapticEvent::Click | HapticEvent::ShapeSnap => {
                HapticWaveform::Click
            }
            HapticEvent::Success
            | HapticEvent::UndoComplete
            | HapticEvent::RedoComplete
            | HapticEvent::SaveSuccess => HapticWaveform::Success,
            HapticEvent::Error | HapticEvent::SaveError | HapticEvent::InvalidAction => {
                HapticWaveform::Error
            }
        }
    }

    /// Whether this pulse is allowed to cut active continuous inking feedback.
    /// SimpleHaptics plays one feedback at a time, so a one-shot pulse replaces
    /// (chops) a running continuous waveform. Only serious attention/failure
    /// events earn that interruption; routine pulses (tool select, click,
    /// success, undo/redo/save success, shape snap) are suppressed mid-stroke
    /// so the writing texture stays smooth.
    pub fn may_interrupt_continuous(self) -> bool {
        matches!(
            self,
            HapticEvent::Error | HapticEvent::SaveError | HapticEvent::InvalidAction
        )
    }
}

/// Platform-neutral names for the waveforms this app uses. Windows maps these
/// to `KnownSimpleHapticsControllerWaveforms`; other platforms may map or drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HapticWaveform {
    InkContinuous,
    PencilContinuous,
    MarkerContinuous,
    ChiselMarkerContinuous,
    EraserContinuous,
    Click,
    Success,
    Error,
}

impl HapticWaveform {
    /// Stable diagnostic name (used by the haptics timeline and the manual
    /// waveform tests; never a pointer id or device identifier).
    pub fn name(self) -> &'static str {
        match self {
            HapticWaveform::InkContinuous => "InkContinuous",
            HapticWaveform::PencilContinuous => "PencilContinuous",
            HapticWaveform::MarkerContinuous => "MarkerContinuous",
            HapticWaveform::ChiselMarkerContinuous => "ChiselMarkerContinuous",
            HapticWaveform::EraserContinuous => "EraserContinuous",
            HapticWaveform::Click => "Click",
            HapticWaveform::Success => "Success",
            HapticWaveform::Error => "Error",
        }
    }

    /// Inverse of `name`, for the manual waveform test command.
    pub fn from_name(name: &str) -> Option<HapticWaveform> {
        Some(match name {
            "InkContinuous" => HapticWaveform::InkContinuous,
            "PencilContinuous" => HapticWaveform::PencilContinuous,
            "MarkerContinuous" => HapticWaveform::MarkerContinuous,
            "ChiselMarkerContinuous" => HapticWaveform::ChiselMarkerContinuous,
            "EraserContinuous" => HapticWaveform::EraserContinuous,
            "Click" => HapticWaveform::Click,
            "Success" => HapticWaveform::Success,
            "Error" => HapticWaveform::Error,
            _ => return None,
        })
    }

    pub fn is_continuous(self) -> bool {
        matches!(
            self,
            HapticWaveform::InkContinuous
                | HapticWaveform::PencilContinuous
                | HapticWaveform::MarkerContinuous
                | HapticWaveform::ChiselMarkerContinuous
                | HapticWaveform::EraserContinuous
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HapticsCapabilities {
    pub supported: bool,
    pub supports_intensity: bool,
    pub supports_play_count: bool,
    pub supports_duration: bool,
    pub supported_waveforms: Vec<HapticWaveform>,
}

impl HapticsCapabilities {
    pub fn unsupported() -> Self {
        Self::default()
    }

    pub fn supports(&self, waveform: HapticWaveform) -> bool {
        self.supported && self.supported_waveforms.contains(&waveform)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum HapticsError {
    Unsupported,
    NoNativePointerId,
    NotPen,
    BackendUnavailable,
    WaveformUnsupported,
    Platform(String),
}

pub type HapticsResult<T> = Result<T, HapticsError>;

/// Platform backend contract. Implementations must be quiet: an error result
/// means "this pointer/device can't do that", never something worth surfacing
/// to the user. The manager treats every error as a no-op.
pub trait HapticsBackend: Send {
    fn is_supported(&self, pointer_id: NativePointerId) -> bool;
    fn detect_capabilities(&mut self, pointer_id: NativePointerId) -> HapticsCapabilities;
    /// Returns the waveform that was ACTUALLY sent to the device, which may
    /// differ from the tool's preferred waveform. The manager books active
    /// continuous feedback from this return value only — never from its own
    /// prediction — so diagnostics can't claim continuous feedback that the
    /// device never played.
    fn start_tool_feedback(
        &mut self,
        pointer_id: NativePointerId,
        tool: HapticTool,
    ) -> HapticsResult<HapticWaveform>;
    /// Intensity-aware variant. The manager calls this only after
    /// `detect_capabilities` reported `supports_intensity`; backends without
    /// a real intensity path inherit this default, which ignores intensity —
    /// truthful because such backends never report intensity support.
    fn start_tool_feedback_with_intensity(
        &mut self,
        pointer_id: NativePointerId,
        tool: HapticTool,
        _intensity: f32,
    ) -> HapticsResult<HapticWaveform> {
        self.start_tool_feedback(pointer_id, tool)
    }
    fn stop_feedback(&mut self, pointer_id: NativePointerId) -> HapticsResult<()>;
    fn stop_all(&mut self);
    fn pulse_click(&mut self, pointer_id: NativePointerId) -> HapticsResult<()>;
    fn pulse_success(&mut self, pointer_id: NativePointerId) -> HapticsResult<()>;
    fn pulse_error(&mut self, pointer_id: NativePointerId) -> HapticsResult<()>;
}

/// Pick the waveform for a tool given detected capabilities: prefer the
/// tool-specific continuous waveform, fall back to `InkContinuous`, otherwise
/// no feedback at all.
pub fn preferred_waveform_for_tool(tool: HapticTool) -> HapticWaveform {
    match tool {
        HapticTool::Pen => HapticWaveform::InkContinuous,
        HapticTool::Pencil => HapticWaveform::PencilContinuous,
        HapticTool::Highlighter => HapticWaveform::ChiselMarkerContinuous,
        HapticTool::Eraser => HapticWaveform::EraserContinuous,
    }
}

pub fn waveform_for_tool(tool: HapticTool, caps: &HapticsCapabilities) -> Option<HapticWaveform> {
    let preferred = preferred_waveform_for_tool(tool);
    if caps.supports(preferred) {
        Some(preferred)
    } else if caps.supports(HapticWaveform::InkContinuous) {
        Some(HapticWaveform::InkContinuous)
    } else {
        None
    }
}

/// Coarse pressure buckets for intensity-capable pens: 3 levels, so feedback
/// restarts happen on real pressure shifts, never per floating-point wiggle.
const INTENSITY_BUCKET_LOW_THRESHOLD: f32 = 0.33;
const INTENSITY_BUCKET_HIGH_THRESHOLD: f32 = 0.66;
const INTENSITY_BUCKET_HYSTERESIS: f32 = 0.05;

pub fn intensity_bucket(pressure: f32, current: Option<u8>) -> u8 {
    match current {
        Some(0) if pressure <= INTENSITY_BUCKET_LOW_THRESHOLD + INTENSITY_BUCKET_HYSTERESIS => 0,
        Some(1)
            if (INTENSITY_BUCKET_LOW_THRESHOLD - INTENSITY_BUCKET_HYSTERESIS
                ..=INTENSITY_BUCKET_HIGH_THRESHOLD + INTENSITY_BUCKET_HYSTERESIS)
                .contains(&pressure) =>
        {
            1
        }
        Some(2) if pressure >= INTENSITY_BUCKET_HIGH_THRESHOLD - INTENSITY_BUCKET_HYSTERESIS => 2,
        _ if pressure < INTENSITY_BUCKET_LOW_THRESHOLD => 0,
        _ if pressure < INTENSITY_BUCKET_HIGH_THRESHOLD => 1,
        _ => 2,
    }
}

/// Intensity value sent for a bucket. Floor of 0.6: field testing showed the
/// old 0.4 light-pressure level rendered imperceptibly on real pens while a
/// full-strength Click was clearly felt — the floor must stay above the
/// device's perceptibility threshold or continuous feedback "works" only in
/// diagnostics. 0.0 would silently disable feedback.
pub fn intensity_for_bucket(bucket: u8) -> f32 {
    match bucket {
        0 => 0.6,
        1 => 0.8,
        _ => 1.0,
    }
}

/// The stroke-lifecycle signal extracted from an `InputEvent`. Copy-cheap so
/// the hot pointer path can capture it before the event moves into the engine
/// and apply it to the haptics manager afterwards — no clones, no allocation.
/// `pressure`/`timestamp` ride along so the manager's intensity bucketing and
/// throttling stay deterministic (event time, not wall-clock reads) and
/// hardware-free testable. (`pressure` is f32, so no `Eq` derive.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HapticCue {
    StrokeBegin {
        pointer: Option<NativePointerId>,
        tool: Option<HapticTool>,
        pressure: Option<f32>,
        timestamp: u64,
    },
    StrokeUpdate {
        pointer: Option<NativePointerId>,
        tool: Option<HapticTool>,
        pressure: Option<f32>,
        timestamp: u64,
    },
    StrokeEnd {
        pointer: Option<NativePointerId>,
    },
    StrokeCancel {
        pointer: Option<NativePointerId>,
        reason: &'static str,
    },
    /// The engine actually deleted/split strokes this event (not merely an
    /// eraser moving over empty space). Built by the two call sites from the
    /// RenderPacket after `handle_pointer_event`, never guessed from motion.
    EraseCommit {
        pointer: Option<NativePointerId>,
        erased_count: u32,
        timestamp: u64,
    },
    None,
}

impl HapticCue {
    pub fn from_input_event(event: &InputEvent) -> HapticCue {
        if !matches!(event.pointer_type, PointerType::Pen) {
            return HapticCue::None;
        }
        let pointer = event.native_pointer_id;
        let pressure = event.pressure;
        let timestamp = event.timestamp;
        let tool = if event.has_stylus_eraser_intent() {
            Some(HapticTool::Eraser)
        } else {
            event
                .temporary_tool_type
                .as_ref()
                .or(event.tool_type.as_ref())
                .and_then(HapticTool::from_tool_type)
        };
        match event.event_type {
            InputEventType::PointerDown => HapticCue::StrokeBegin {
                pointer,
                tool,
                pressure,
                timestamp,
            },
            InputEventType::PointerMove => HapticCue::StrokeUpdate {
                pointer,
                tool,
                pressure,
                timestamp,
            },
            InputEventType::PointerUp => HapticCue::StrokeEnd { pointer },
            InputEventType::PointerCancel => HapticCue::StrokeCancel {
                pointer,
                reason: "pointer cancel",
            },
            InputEventType::PointerLeave => HapticCue::StrokeCancel {
                pointer,
                reason: "pointer leave",
            },
            _ => HapticCue::None,
        }
    }
}
