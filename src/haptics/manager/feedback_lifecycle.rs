use super::backend_result::haptics_error_result;
use super::{ActiveHapticFeedback, HapticManager};
use crate::haptics::types::{
    intensity_bucket, intensity_for_bucket, waveform_for_tool, HapticTool, HapticsBackend,
    NativePointerId,
};

impl<B: HapticsBackend> HapticManager<B> {
    /// Pointer capture lost or app deactivated. With a known pointer stop just
    /// that pointer; with none, stop everything (safe: feedback is per-pen and
    /// restarts on the next stroke begin).
    pub fn on_lost_capture(&mut self, pointer: Option<NativePointerId>) {
        self.last_stop_reason = Some("lost capture");
        match pointer {
            Some(pointer) => {
                let was_active = self.active_feedback.contains_key(&pointer);
                self.stop_feedback(pointer);
                self.last_backend_attempted = was_active;
                self.last_backend_result = Some(if was_active { "stopped" } else { "not_active" });
            }
            None => {
                let had_active = !self.active_feedback.is_empty();
                self.stop_all();
                self.last_backend_attempted = had_active;
                self.last_backend_result = Some(if had_active { "stopped" } else { "not_active" });
            }
        }
    }

    pub fn start_tool_feedback(&mut self, pointer: NativePointerId, tool: HapticTool) {
        self.begin_feedback(pointer, tool, None, 0, true);
    }

    /// Start (or restart with a new intensity bucket) the continuous feedback
    /// for a tool. The single place that talks to the backend for continuous
    /// feedback, so the skip logic below is the global spam bound: identical
    /// tool + waveform + bucket never re-sends.
    pub(super) fn begin_feedback(
        &mut self,
        pointer: NativePointerId,
        tool: HapticTool,
        pressure: Option<f32>,
        timestamp: u64,
        initial: bool,
    ) {
        if !self.settings.enabled {
            self.last_backend_attempted = false;
            self.last_backend_result = Some("haptics_disabled");
            return;
        }
        let caps = self.capabilities(pointer);
        if !caps.supported {
            self.last_backend_attempted = true;
            self.last_backend_result = Some("no_pen_device_or_controller");
            return;
        }
        let Some(waveform) = waveform_for_tool(tool, &caps) else {
            // Tool has no playable waveform on this pen; make sure nothing
            // from a previous tool keeps buzzing.
            self.last_stop_reason = Some("no waveform for tool on this pen");
            self.last_backend_attempted = true;
            self.last_backend_result = Some("unsupported_waveform");
            self.stop_feedback(pointer);
            return;
        };
        self.last_requested_waveform_name = Some(waveform.name());
        // Intensity buckets only when the pen truthfully reports intensity
        // support; otherwise plain continuous. Stroke begin and tool
        // transitions start at a tool-specific bucket regardless of the light
        // pen-down contact pressure: starting from the raw contact pressure
        // (typically near zero) would begin below the perceptibility floor
        // (the "Arm Test click is felt but writing is not" symptom). The
        // per-tool bucket keeps writing subtle yet felt; pressure buckets take
        // over from the first throttled update.
        let bucket = if caps.supports_intensity {
            if initial {
                Some(initial_intensity_bucket_for_tool(tool))
            } else {
                pressure.map(|pressure| intensity_bucket(pressure, None))
            }
        } else {
            None
        };
        if self.active_feedback.get(&pointer).is_some_and(|active| {
            active.tool == tool && active.waveform == waveform && active.intensity_bucket == bucket
        }) {
            self.last_backend_attempted = false;
            self.last_backend_result = Some("already_active");
            return;
        }
        self.last_backend_attempted = true;
        self.last_requested_intensity = bucket.map(intensity_for_bucket);
        let outcome = match bucket {
            Some(bucket) => self.backend.start_tool_feedback_with_intensity(
                pointer,
                tool,
                intensity_for_bucket(bucket),
            ),
            None => self.backend.start_tool_feedback(pointer, tool),
        };
        if let Ok(sent) = &outcome {
            self.last_actual_waveform_name = Some(sent.name());
        }
        match outcome {
            // Book only what the device actually plays. A one-shot fallback
            // (e.g. Click) is not continuous feedback: nothing stays active,
            // nothing needs stopping later, and diagnostics must not claim
            // a continuous waveform the user never feels.
            Ok(sent) if sent.is_continuous() => {
                self.active_feedback.insert(
                    pointer,
                    ActiveHapticFeedback {
                        tool,
                        waveform: sent,
                        intensity_bucket: bucket,
                        last_intensity_update_ms: timestamp,
                    },
                );
                self.last_backend_result = Some("sent");
            }
            Ok(_) => {
                // Quiet no-op; drop any stale active entry.
                self.last_stop_reason = Some("backend did not start continuous feedback");
                self.last_backend_result = Some("click_fallback");
                self.active_feedback.remove(&pointer);
            }
            Err(error) => {
                // Quiet no-op; drop any stale active entry.
                self.last_stop_reason = Some("backend did not start continuous feedback");
                self.last_backend_result = Some(haptics_error_result(&error));
                self.active_feedback.remove(&pointer);
            }
        }
    }

    pub fn stop_feedback(&mut self, pointer: NativePointerId) {
        if self.active_feedback.remove(&pointer).is_some() {
            let _ = self.backend.stop_feedback(pointer);
        }
        // Caches are bounded by active pointers: re-detect on the next stroke.
        self.capability_cache.remove(&pointer);
    }

    pub fn stop_all(&mut self) {
        self.backend.stop_all();
        self.active_feedback.clear();
        self.capability_cache.clear();
    }
}

/// Initial intensity bucket for a tool's continuous feedback, applied on
/// stroke begin / tool transition before pressure buckets take over. Pens
/// start subtle (bucket 1 = 0.8) so writing feels quiet and natural; the
/// eraser starts firmer (bucket 2 = 1.0) because coarse erasing wants clearer
/// tactile confirmation. All buckets sit above the perceptibility floor
/// (bucket 0 = 0.6), so even the subtle start is still felt.
// ponytail: hardware-tuning knob — if bucket 1 proves imperceptible on target
// pens, raise pens to bucket 2 here; the floor lives in intensity_for_bucket.
fn initial_intensity_bucket_for_tool(tool: HapticTool) -> u8 {
    match tool {
        HapticTool::Pen | HapticTool::Pencil | HapticTool::Highlighter => 1,
        HapticTool::Eraser => 2,
    }
}
