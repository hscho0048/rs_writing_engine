use super::backend_result::haptics_error_result;
use super::HapticManager;
use crate::haptics::types::{
    HapticEvent, HapticWaveform, HapticsBackend, HapticsCapabilities, NativePointerId,
};

impl<B: HapticsBackend> HapticManager<B> {
    /// Short pulse for a UI action, played on the pen currently in range (if
    /// any). Quiet no-op without a native pointer id or on unsupported pens.
    pub fn pulse(&mut self, pointer: Option<NativePointerId>, event: HapticEvent) {
        if !self.settings.enabled {
            self.last_backend_attempted = false;
            self.last_backend_result = Some("haptics_disabled");
            return;
        }
        let Some(pointer) = pointer else {
            self.last_backend_attempted = false;
            self.last_backend_result = Some("no_native_pointer");
            return;
        };
        // Routine pulses must not chop active continuous inking feedback
        // (SimpleHaptics plays one feedback at a time). Only serious
        // attention/failure events may interrupt. Mirrors the EraseCommit
        // guard in cue_routing so diagnostics read the same on both paths.
        if self.active_feedback.contains_key(&pointer) && !event.may_interrupt_continuous() {
            self.last_backend_attempted = false;
            self.last_backend_result = Some("continuous_active");
            return;
        }
        let caps = self.capabilities(pointer);
        if !caps.supported {
            self.last_backend_attempted = true;
            self.last_backend_result = Some("no_pen_device_or_controller");
            return;
        }
        let waveform = if caps.supports(event.waveform()) {
            event.waveform()
        } else if caps.supports(HapticWaveform::Click) {
            HapticWaveform::Click
        } else {
            self.last_backend_attempted = true;
            self.last_backend_result = Some("unsupported_waveform");
            return;
        };
        self.last_backend_attempted = true;
        let result = match waveform {
            HapticWaveform::Success => self.backend.pulse_success(pointer),
            HapticWaveform::Error => self.backend.pulse_error(pointer),
            _ => self.backend.pulse_click(pointer),
        };
        self.last_backend_result = Some(match result {
            Ok(()) => "sent",
            Err(error) => haptics_error_result(&error),
        });
    }

    pub(super) fn capabilities(&mut self, pointer: NativePointerId) -> HapticsCapabilities {
        if let Some(caps) = self.capability_cache.get(&pointer) {
            return caps.clone();
        }
        let caps = self.backend.detect_capabilities(pointer);
        self.capability_cache.insert(pointer, caps.clone());
        caps
    }
}
