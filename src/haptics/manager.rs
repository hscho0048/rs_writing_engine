use std::collections::HashMap;

use super::types::{
    intensity_bucket, intensity_for_bucket, waveform_for_tool, HapticCue, HapticEvent, HapticTool,
    HapticWaveform, HapticsBackend, HapticsCapabilities, HapticsError, NativePointerId,
};

/// Minimum event-time between intensity restarts of continuous feedback.
/// Bucket changes inside this window are ignored (the next update past the
/// window applies them), so backend calls stay bounded regardless of the
/// pointer-move rate.
const INTENSITY_THROTTLE_MS: u64 = 100;

/// Minimum event-time between erase-commit pulses, so mowing through many
/// strokes reads as ticks rather than a buzz.
const ERASE_PULSE_THROTTLE_MS: u64 = 150;

/// Bounded haptics event timeline capacity. Small on purpose: enough to
/// reconstruct a full stroke (begin, bucket changes, transitions, end) after
/// it happened, without unbounded growth or per-move flooding.
pub const TIMELINE_CAPACITY: usize = 32;

/// One entry in the bounded haptics timeline. Diagnostic-safe by
/// construction: static strings + numbers only — the struct has no field
/// that could carry a raw native pointer id.
#[derive(Clone, Copy, Debug)]
pub struct HapticTimelineEvent {
    pub seq: u64,
    /// Event-time (ms) from the input pipeline; 0 for events without one.
    pub timestamp_ms: u64,
    pub source: &'static str,
    pub event: &'static str,
    pub requested_waveform: Option<&'static str>,
    pub actual_waveform: Option<&'static str>,
    pub requested_intensity: Option<f32>,
    pub backend_attempted: bool,
    pub backend_result: Option<&'static str>,
    /// Whether continuous feedback was active AFTER this event — the field
    /// that proves whether a stroke's feedback survived past its begin.
    pub active_after: bool,
    pub stop_reason: Option<&'static str>,
}

/// Runtime haptics settings. The build-time gate is the shell's optional
/// `stylus-haptics` cargo feature; supported builds default to normal
/// stroke feedback, while the frontend applies the user's persisted Settings
/// toggle at startup. `intensity` is stored for the settings surface; the
/// Windows backend sends pressure-bucketed intensity only when the controller
/// reports intensity support.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HapticsSettings {
    pub enabled: bool,
    pub intensity: Option<f32>,
}

impl Default for HapticsSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveHapticFeedback {
    pub tool: HapticTool,
    /// The waveform the backend reported as ACTUALLY sent (never the
    /// prediction), and always continuous — click-like sends are not booked.
    pub waveform: HapticWaveform,
    /// `Some(bucket)` only when the pen supports intensity and the feedback
    /// was started with an intensity value; `None` = plain continuous.
    pub intensity_bucket: Option<u8>,
    /// Event timestamp (ms) of the last intensity (re)start, for throttling.
    pub last_intensity_update_ms: u64,
}

/// Tracks continuous feedback per active pointer and caches capability
/// detection per pointer. Both maps are bounded by pointers currently in use
/// (in practice: one pen) and are cleared on stroke end/cancel/lost capture,
/// so nothing grows and no feedback can outlive its pointer.
pub struct HapticManager<B: HapticsBackend> {
    backend: B,
    settings: HapticsSettings,
    active_feedback: HashMap<NativePointerId, ActiveHapticFeedback>,
    capability_cache: HashMap<NativePointerId, HapticsCapabilities>,
    /// Event-time of the last erase-commit pulse (throttle state).
    last_erase_pulse_ms: u64,
    /// Diagnostics only: last cue kind handled and last reason feedback
    /// stopped. Static strings — no allocation on the pointer path.
    last_event: Option<&'static str>,
    last_stop_reason: Option<&'static str>,
    last_backend_attempted: bool,
    last_backend_result: Option<&'static str>,
    /// Per-cue waveform/intensity truth, cleared at the top of `apply_cue`
    /// and filled by `begin_feedback` — feeds the timeline entry.
    last_requested_waveform_name: Option<&'static str>,
    last_actual_waveform_name: Option<&'static str>,
    last_requested_intensity: Option<f32>,
    /// Who is driving cues right now (normal_overlay_stroke /
    /// browser_fallback_stroke / …). Set by the call sites before apply_cue.
    cue_source: &'static str,
    /// Bounded event timeline (see `TIMELINE_CAPACITY`).
    timeline: std::collections::VecDeque<HapticTimelineEvent>,
    timeline_seq: u64,
}

include!("manager/constructors_state.rs");
include!("manager/cue_routing.rs");
include!("manager/feedback_lifecycle.rs");
include!("manager/waveform_pulses.rs");
include!("manager/free_helpers.rs");

#[cfg(test)]
mod tests {
    include!("manager/test_support.rs");
    include!("manager/test_cases.rs");
}
