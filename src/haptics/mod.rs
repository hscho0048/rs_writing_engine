//! Platform-neutral stylus haptics.
//!
//! The core engine stays unaware of any platform haptics objects; this module
//! only defines plain types, a backend trait, a no-op backend, and a small
//! manager that tracks per-pointer feedback state. Platform shells (e.g. the
//! Windows/Tauri desktop app) provide a real `HapticsBackend` and drive the
//! manager beside — never inside — the stroke pipeline.
//!
//! Design rules enforced here:
//! - continuous feedback starts on stroke begin and stops on stroke
//!   end/cancel/leave/lost-capture/app-deactivate — never per input sample;
//! - unsupported hardware is a quiet no-op, never an error surfaced to the app;
//! - caches are bounded by active pointer ids and cleared on pointer end.

pub mod manager;
pub mod null;
pub mod types;

pub use manager::{
    ActiveHapticFeedback, HapticManager, HapticTimelineEvent, HapticsSettings, TIMELINE_CAPACITY,
};
pub use null::NoopHapticsBackend;
pub use types::{
    intensity_bucket, intensity_for_bucket, preferred_waveform_for_tool, waveform_for_tool,
    HapticCue, HapticEvent, HapticTool, HapticWaveform, HapticsBackend, HapticsCapabilities,
    HapticsError, HapticsResult, NativePointerId,
};
