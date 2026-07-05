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

impl<B: HapticsBackend> HapticManager<B> {
    pub fn new(backend: B) -> Self {
        Self::with_settings(backend, HapticsSettings::default())
    }

    pub fn with_settings(backend: B, settings: HapticsSettings) -> Self {
        Self {
            backend,
            settings,
            active_feedback: HashMap::new(),
            capability_cache: HashMap::new(),
            last_erase_pulse_ms: 0,
            last_event: None,
            last_stop_reason: None,
            last_backend_attempted: false,
            last_backend_result: None,
            last_requested_waveform_name: None,
            last_actual_waveform_name: None,
            last_requested_intensity: None,
            cue_source: "unknown",
            timeline: std::collections::VecDeque::with_capacity(TIMELINE_CAPACITY),
            timeline_seq: 0,
        }
    }

    /// Name the origin of subsequent cues (diagnostics only). Call sites:
    /// native overlay consumer = "normal_overlay_stroke", browser command
    /// path = "browser_fallback_stroke".
    pub fn set_cue_source(&mut self, source: &'static str) {
        self.cue_source = source;
    }

    /// Snapshot of the bounded timeline, oldest first.
    pub fn timeline_events(&self) -> Vec<HapticTimelineEvent> {
        self.timeline.iter().copied().collect()
    }

    /// Record an event that happened outside the cue path (manual waveform
    /// tests, manual stop). Static strings only — never pointer ids.
    pub fn record_external(
        &mut self,
        source: &'static str,
        event: &'static str,
        requested_waveform: Option<&'static str>,
        backend_result: &'static str,
    ) {
        let entry = HapticTimelineEvent {
            seq: 0, // assigned in push_timeline
            timestamp_ms: 0,
            source,
            event,
            requested_waveform,
            actual_waveform: None,
            requested_intensity: None,
            backend_attempted: true,
            backend_result: Some(backend_result),
            active_after: !self.active_feedback.is_empty(),
            stop_reason: None,
        };
        self.push_timeline_entry(entry);
    }

    fn push_timeline_entry(&mut self, mut entry: HapticTimelineEvent) {
        if self.timeline.len() == TIMELINE_CAPACITY {
            self.timeline.pop_front();
        }
        self.timeline_seq += 1;
        entry.seq = self.timeline_seq;
        self.timeline.push_back(entry);
    }

    /// Diagnostics: last cue kind the state machine handled.
    pub fn last_event(&self) -> Option<&'static str> {
        self.last_event
    }

    /// Diagnostics: why feedback last stopped.
    pub fn last_stop_reason(&self) -> Option<&'static str> {
        self.last_stop_reason
    }

    pub fn last_backend_attempted(&self) -> bool {
        self.last_backend_attempted
    }

    pub fn last_backend_result(&self) -> Option<&'static str> {
        self.last_backend_result
    }

    pub fn is_enabled(&self) -> bool {
        self.settings.enabled
    }

    /// Disabling immediately stops all active feedback.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.settings.enabled = enabled;
        if !enabled {
            self.last_stop_reason = Some("haptics disabled");
            self.stop_all();
        }
    }

    /// Backend access for platform diagnostics surfaces only (status
    /// snapshots, test pulses). Normal feedback must go through the manager
    /// so enabled/cache/lifecycle state stays consistent.
    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn active_count(&self) -> usize {
        self.active_feedback.len()
    }

    pub fn cached_capability_count(&self) -> usize {
        self.capability_cache.len()
    }

    /// Apply a stroke-lifecycle cue extracted from an input event. This is
    /// the only entry point on the pointer path. Deterministic state machine:
    /// begin starts continuous feedback (with an intensity bucket when the
    /// pen supports intensity); update reacts ONLY to a tool change or a
    /// throttled intensity-bucket change — never per sample; erase-commit
    /// pulses only on actual deletions; end/cancel stop and clear.
    ///
    /// Every consequential cue lands in the bounded timeline so a stroke can
    /// be reconstructed AFTER it happened; per-move no-op updates are
    /// filtered (they would flush the whole ring within a second).
    pub fn apply_cue(&mut self, cue: HapticCue) {
        self.last_requested_waveform_name = None;
        self.last_actual_waveform_name = None;
        self.last_requested_intensity = None;
        let stop_before = self.last_stop_reason;
        let (cue_name, timestamp) = match &cue {
            HapticCue::StrokeBegin { timestamp, .. } => ("stroke_begin", *timestamp),
            HapticCue::StrokeUpdate { timestamp, .. } => ("stroke_update", *timestamp),
            HapticCue::StrokeEnd { .. } => ("stroke_end", 0),
            HapticCue::StrokeCancel { .. } => ("stroke_cancel", 0),
            HapticCue::EraseCommit { timestamp, .. } => ("erase_commit", *timestamp),
            HapticCue::None => ("none", 0),
        };
        self.apply_cue_inner(cue);
        if matches!(cue_name, "none") {
            return;
        }
        // Per-move silence filter: an update that did nothing is the normal
        // steady state at 100+ Hz and must not flood the ring.
        if cue_name == "stroke_update"
            && matches!(
                self.last_backend_result,
                Some("already_active") | Some("throttled_or_same_bucket") | Some("not_active")
            )
        {
            return;
        }
        // last_event names the effective transition (tool_transition /
        // intensity_bucket_change happen under a stroke_update cue).
        let event = self.last_event.unwrap_or(cue_name);
        let stop_reason = if self.last_stop_reason != stop_before
            || matches!(event, "stroke_end" | "stroke_cancel")
        {
            self.last_stop_reason
        } else {
            None
        };
        let entry = HapticTimelineEvent {
            seq: 0,
            timestamp_ms: timestamp,
            source: self.cue_source,
            event,
            requested_waveform: self.last_requested_waveform_name,
            actual_waveform: self.last_actual_waveform_name,
            requested_intensity: self.last_requested_intensity,
            backend_attempted: self.last_backend_attempted,
            backend_result: self.last_backend_result,
            active_after: !self.active_feedback.is_empty(),
            stop_reason,
        };
        self.push_timeline_entry(entry);
    }

    fn apply_cue_inner(&mut self, cue: HapticCue) {
        match cue {
            HapticCue::StrokeBegin {
                pointer: Some(pointer),
                tool: Some(tool),
                pressure,
                timestamp,
            } => {
                self.last_event = Some("stroke_begin");
                self.begin_feedback(pointer, tool, pressure, timestamp, true);
            }
            HapticCue::StrokeBegin { pointer: None, .. } => {
                self.last_event = Some("stroke_begin");
                self.last_backend_attempted = false;
                self.last_backend_result = Some("no_native_pointer");
            }
            HapticCue::StrokeBegin {
                pointer: Some(pointer),
                tool: None,
                ..
            } => {
                self.last_event = Some("stroke_begin");
                self.last_stop_reason = Some("no haptic tool for stroke");
                self.last_backend_attempted = false;
                self.last_backend_result = Some("no_haptic_tool");
                self.stop_feedback(pointer);
            }
            HapticCue::StrokeUpdate {
                pointer: Some(pointer),
                tool,
                pressure,
                timestamp,
            } => {
                // No per-sample haptic calls: react only to a tool change
                // (e.g. barrel-button eraser) or a throttled bucket change.
                let Some(active) = self.active_feedback.get(&pointer).copied() else {
                    self.last_backend_attempted = false;
                    self.last_backend_result = Some("not_active");
                    return;
                };
                match tool {
                    Some(tool) if tool != active.tool => {
                        self.last_event = Some("tool_transition");
                        // begin_feedback replaces the running waveform (the
                        // device plays one feedback at a time); no extra
                        // transition pulse — it would cut the new continuous
                        // feedback on SimpleHaptics hardware.
                        self.begin_feedback(pointer, tool, pressure, timestamp, true);
                    }
                    Some(tool) => {
                        let (Some(current), Some(pressure)) = (active.intensity_bucket, pressure)
                        else {
                            self.last_backend_attempted = false;
                            self.last_backend_result = Some("already_active");
                            return; // plain continuous: nothing to do per move
                        };
                        let next = intensity_bucket(pressure);
                        if next != current
                            && timestamp.saturating_sub(active.last_intensity_update_ms)
                                >= INTENSITY_THROTTLE_MS
                        {
                            self.last_event = Some("intensity_bucket_change");
                            self.begin_feedback(pointer, tool, Some(pressure), timestamp, false);
                        } else {
                            self.last_backend_attempted = false;
                            self.last_backend_result = Some("throttled_or_same_bucket");
                        }
                    }
                    None => {
                        self.last_event = Some("stroke_update");
                        self.last_stop_reason = Some("haptic tool lost mid-stroke");
                        self.last_backend_attempted = false;
                        self.last_backend_result = Some("no_haptic_tool");
                        self.stop_feedback(pointer);
                    }
                }
            }
            HapticCue::StrokeUpdate { pointer: None, .. } => {
                self.last_event = Some("stroke_update");
                self.last_backend_attempted = false;
                self.last_backend_result = Some("no_native_pointer");
            }
            HapticCue::StrokeEnd { pointer: Some(p) } => {
                self.last_event = Some("stroke_end");
                self.last_stop_reason = Some("stroke end");
                let was_active = self.active_feedback.contains_key(&p);
                self.stop_feedback(p);
                self.last_backend_attempted = was_active;
                self.last_backend_result = Some(if was_active { "stopped" } else { "not_active" });
            }
            HapticCue::StrokeEnd { pointer: None } => {
                self.last_event = Some("stroke_end");
                self.last_stop_reason = Some("stroke end");
                self.last_backend_attempted = false;
                self.last_backend_result = Some("no_native_pointer");
            }
            HapticCue::StrokeCancel {
                pointer: Some(p),
                reason,
            } => {
                self.last_event = Some("stroke_cancel");
                self.last_stop_reason = Some(reason);
                let was_active = self.active_feedback.contains_key(&p);
                self.stop_feedback(p);
                self.last_backend_attempted = was_active;
                self.last_backend_result = Some(if was_active { "stopped" } else { "not_active" });
            }
            HapticCue::StrokeCancel {
                pointer: None,
                reason,
            } => {
                self.last_event = Some("stroke_cancel");
                self.last_stop_reason = Some(reason);
                self.last_backend_attempted = false;
                self.last_backend_result = Some("no_native_pointer");
            }
            HapticCue::EraseCommit {
                pointer,
                erased_count,
                timestamp,
            } => {
                // Pulse only for ACTUAL deletions, and never on top of a
                // running continuous eraser feedback (SimpleHaptics plays one
                // feedback at a time — a pulse would cut it). The pulse is
                // the erase feedback for click-only pens.
                if erased_count == 0 {
                    self.last_event = Some("erase_commit");
                    self.last_backend_attempted = false;
                    self.last_backend_result = Some("no_erase");
                    return;
                }
                self.last_event = Some("erase_commit");
                let Some(pointer) = pointer else {
                    self.last_backend_attempted = false;
                    self.last_backend_result = Some("no_native_pointer");
                    return;
                };
                if !self.settings.enabled {
                    self.last_backend_attempted = false;
                    self.last_backend_result = Some("haptics_disabled");
                    return;
                }
                if self.active_feedback.contains_key(&pointer) {
                    self.last_backend_attempted = false;
                    self.last_backend_result = Some("continuous_active");
                    return;
                }
                if timestamp.saturating_sub(self.last_erase_pulse_ms) < ERASE_PULSE_THROTTLE_MS {
                    self.last_backend_attempted = false;
                    self.last_backend_result = Some("throttled");
                    return;
                }
                if !self.capabilities(pointer).supports(HapticWaveform::Click) {
                    self.last_backend_attempted = true;
                    self.last_backend_result = Some("unsupported_waveform");
                    return;
                }
                self.last_erase_pulse_ms = timestamp;
                self.last_backend_attempted = true;
                self.last_backend_result = match self.backend.pulse_click(pointer) {
                    Ok(()) => Some("sent"),
                    Err(error) => Some(haptics_error_result(&error)),
                };
            }
            _ => {}
        }
    }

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
    fn begin_feedback(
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
        // transitions start at MAX-SAFE intensity regardless of the initial
        // contact pressure: pen-down pressure is typically light, and a
        // 0.x-intensity continuous start is imperceptible on real hardware
        // (the "Arm Test click is felt but writing is not" symptom).
        // Pressure buckets take over from the first throttled update.
        let bucket = if caps.supports_intensity {
            if initial {
                Some(2)
            } else {
                pressure.map(intensity_bucket)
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

    fn capabilities(&mut self, pointer: NativePointerId) -> HapticsCapabilities {
        if let Some(caps) = self.capability_cache.get(&pointer) {
            return caps.clone();
        }
        let caps = self.backend.detect_capabilities(pointer);
        self.capability_cache.insert(pointer, caps.clone());
        caps
    }
}

fn haptics_error_result(error: &HapticsError) -> &'static str {
    match error {
        HapticsError::Unsupported
        | HapticsError::NoNativePointerId
        | HapticsError::NotPen
        | HapticsError::BackendUnavailable => "no_pen_device_or_controller",
        HapticsError::WaveformUnsupported => "unsupported_waveform",
        HapticsError::Platform(_) => "send_failed",
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::super::null::NoopHapticsBackend;
    use super::super::types::{HapticsError, HapticsResult};
    use super::*;

    #[derive(Default)]
    struct Log {
        detect_calls: usize,
        starts: Vec<(u32, HapticTool)>,
        intensity_starts: Vec<(u32, HapticTool, f32)>,
        stops: Vec<u32>,
        stop_alls: usize,
        pulses: Vec<&'static str>,
    }

    struct FakeBackend {
        supported: bool,
        waveforms: Vec<HapticWaveform>,
        supports_intensity: bool,
        fail_start: bool,
        // Simulates a device whose feedback list lacks the continuous
        // waveform: the backend "sends" a one-shot Click instead.
        substitute_click: bool,
        log: Arc<Mutex<Log>>,
    }

    impl FakeBackend {
        fn new(supported: bool, waveforms: Vec<HapticWaveform>) -> (Self, Arc<Mutex<Log>>) {
            let log = Arc::new(Mutex::new(Log::default()));
            (
                Self {
                    supported,
                    waveforms,
                    supports_intensity: false,
                    fail_start: false,
                    substitute_click: false,
                    log: log.clone(),
                },
                log,
            )
        }

        fn caps(&self) -> HapticsCapabilities {
            HapticsCapabilities {
                supported: self.supported,
                supports_intensity: self.supports_intensity,
                supports_play_count: false,
                supports_duration: false,
                supported_waveforms: self.waveforms.clone(),
            }
        }
    }

    impl HapticsBackend for FakeBackend {
        fn is_supported(&self, _pointer_id: NativePointerId) -> bool {
            self.supported
        }

        fn detect_capabilities(&mut self, _pointer_id: NativePointerId) -> HapticsCapabilities {
            self.log.lock().unwrap().detect_calls += 1;
            self.caps()
        }

        fn start_tool_feedback(
            &mut self,
            pointer_id: NativePointerId,
            tool: HapticTool,
        ) -> HapticsResult<HapticWaveform> {
            if self.fail_start {
                return Err(HapticsError::BackendUnavailable);
            }
            self.log.lock().unwrap().starts.push((pointer_id.0, tool));
            if self.substitute_click {
                return Ok(HapticWaveform::Click);
            }
            let caps = self.caps();
            waveform_for_tool(tool, &caps).ok_or(HapticsError::WaveformUnsupported)
        }

        fn start_tool_feedback_with_intensity(
            &mut self,
            pointer_id: NativePointerId,
            tool: HapticTool,
            intensity: f32,
        ) -> HapticsResult<HapticWaveform> {
            if self.fail_start {
                return Err(HapticsError::BackendUnavailable);
            }
            self.log
                .lock()
                .unwrap()
                .intensity_starts
                .push((pointer_id.0, tool, intensity));
            let caps = self.caps();
            waveform_for_tool(tool, &caps).ok_or(HapticsError::WaveformUnsupported)
        }

        fn stop_feedback(&mut self, pointer_id: NativePointerId) -> HapticsResult<()> {
            self.log.lock().unwrap().stops.push(pointer_id.0);
            Ok(())
        }

        fn stop_all(&mut self) {
            self.log.lock().unwrap().stop_alls += 1;
        }

        fn pulse_click(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
            self.log.lock().unwrap().pulses.push("click");
            Ok(())
        }

        fn pulse_success(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
            self.log.lock().unwrap().pulses.push("success");
            Ok(())
        }

        fn pulse_error(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
            self.log.lock().unwrap().pulses.push("error");
            Ok(())
        }
    }

    const PEN: NativePointerId = NativePointerId(7);

    fn ink_backend() -> (FakeBackend, Arc<Mutex<Log>>) {
        FakeBackend::new(
            true,
            vec![
                HapticWaveform::InkContinuous,
                HapticWaveform::EraserContinuous,
                HapticWaveform::Click,
                HapticWaveform::Success,
            ],
        )
    }

    fn begin(tool: HapticTool) -> HapticCue {
        begin_at(tool, None, 0)
    }

    fn begin_at(tool: HapticTool, pressure: Option<f32>, timestamp: u64) -> HapticCue {
        HapticCue::StrokeBegin {
            pointer: Some(PEN),
            tool: Some(tool),
            pressure,
            timestamp,
        }
    }

    fn update(tool: HapticTool, pressure: Option<f32>, timestamp: u64) -> HapticCue {
        HapticCue::StrokeUpdate {
            pointer: Some(PEN),
            tool: Some(tool),
            pressure,
            timestamp,
        }
    }

    /// RC5 regression guard: a device that plays a one-shot Click instead of
    /// the requested continuous waveform must NOT be booked as active
    /// continuous feedback — that was the "haptics started but only one
    /// click is felt" desync.
    #[test]
    fn click_substitution_is_not_booked_as_active_continuous() {
        let (mut backend, _log) = ink_backend();
        backend.substitute_click = true;
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        assert_eq!(manager.active_count(), 0);
    }

    /// The booked waveform is the backend's actual return value, so a
    /// truthful continuous send is still booked exactly as before.
    #[test]
    fn continuous_send_is_booked_from_actual_waveform() {
        let (backend, _log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        assert_eq!(manager.active_count(), 1);
    }

    fn intensity_backend() -> (FakeBackend, Arc<Mutex<Log>>) {
        let (mut backend, log) = ink_backend();
        backend.supports_intensity = true;
        (backend, log)
    }

    /// The core "why writing was never felt" regression guard: a LIGHT first
    /// contact must still start continuous feedback at max-safe intensity —
    /// pen-down pressure is typically low, and a 0.x start is imperceptible.
    #[test]
    fn stroke_begin_with_light_pressure_starts_at_max_intensity() {
        let (backend, log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.05), 1_000));
        assert_eq!(
            log.lock().unwrap().intensity_starts,
            vec![(7, HapticTool::Pen, 1.0)]
        );
        assert_eq!(manager.active_count(), 1);
    }

    #[test]
    fn timeline_records_begin_send_and_stop_with_source() {
        let (backend, _log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.set_cue_source("normal_overlay_stroke");
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 1_000));
        manager.apply_cue(update(HapticTool::Pen, None, 1_050)); // no-op: filtered
        manager.apply_cue(HapticCue::StrokeEnd { pointer: Some(PEN) });
        let events = manager.timeline_events();
        assert_eq!(events.len(), 2, "no-op updates must not enter the ring");
        assert_eq!(events[0].event, "stroke_begin");
        assert_eq!(events[0].source, "normal_overlay_stroke");
        assert_eq!(events[0].requested_waveform, Some("InkContinuous"));
        assert_eq!(events[0].actual_waveform, Some("InkContinuous"));
        assert!(events[0].backend_attempted);
        assert_eq!(events[0].backend_result, Some("sent"));
        assert!(events[0].active_after, "continuous must survive its begin");
        assert_eq!(events[0].stop_reason, None);
        assert_eq!(events[1].event, "stroke_end");
        assert!(!events[1].active_after);
        assert_eq!(events[1].stop_reason, Some("stroke end"));
        assert_eq!(events[1].backend_result, Some("stopped"));
    }

    #[test]
    fn timeline_is_bounded_at_capacity() {
        let (backend, _log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        for i in 0..(TIMELINE_CAPACITY as u64 + 20) {
            // Alternating begin/end: every cue is consequential => recorded.
            manager.apply_cue(begin_at(HapticTool::Pen, None, i));
            manager.apply_cue(HapticCue::StrokeEnd { pointer: Some(PEN) });
        }
        let events = manager.timeline_events();
        assert_eq!(events.len(), TIMELINE_CAPACITY);
        // Oldest entries were dropped; sequence numbers stay monotonic.
        assert!(events.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    }

    #[test]
    fn timeline_click_fallback_shows_not_active_after_begin() {
        let (mut backend, _log) = ink_backend();
        backend.substitute_click = true;
        let mut manager = HapticManager::new(backend);
        manager.set_cue_source("browser_fallback_stroke");
        manager.apply_cue(begin_at(HapticTool::Pen, None, 1_000));
        let events = manager.timeline_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].actual_waveform, Some("Click"));
        assert_eq!(events[0].backend_result, Some("click_fallback"));
        assert!(
            !events[0].active_after,
            "click fallback must never read as active continuous"
        );
    }

    #[test]
    fn record_external_lands_in_timeline_without_pointer_data() {
        let (backend, _log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.record_external(
            "manual_waveform_test",
            "backend_send",
            Some("InkContinuous"),
            "Sent",
        );
        let events = manager.timeline_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].source, "manual_waveform_test");
        assert_eq!(events[0].requested_waveform, Some("InkContinuous"));
        // Structural guarantee: HapticTimelineEvent has no pointer-id field;
        // this test exists so a future field addition gets reviewed here.
        let _ = (
            events[0].seq,
            events[0].timestamp_ms,
            events[0].source,
            events[0].event,
            events[0].requested_waveform,
            events[0].actual_waveform,
            events[0].requested_intensity,
            events[0].backend_attempted,
            events[0].backend_result,
            events[0].active_after,
            events[0].stop_reason,
        );
    }

    #[test]
    fn stroke_begin_with_intensity_uses_intensity_start() {
        let (backend, log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 1_000));
        let log = log.lock().unwrap();
        // Intensity-capable pen + pressure => intensity path, bucket 2 = 1.0.
        assert_eq!(log.intensity_starts, vec![(7, HapticTool::Pen, 1.0)]);
        assert!(log.starts.is_empty());
    }

    #[test]
    fn pressure_changes_within_same_bucket_do_not_restart_feedback() {
        let (backend, log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 1_000));
        for i in 0..50 {
            // All in bucket 2 (>= 0.66), spread far past the throttle window.
            manager.apply_cue(update(
                HapticTool::Pen,
                Some(0.7 + (i % 3) as f32 * 0.1),
                2_000 + i * 500,
            ));
        }
        assert_eq!(log.lock().unwrap().intensity_starts.len(), 1);
    }

    #[test]
    fn pressure_bucket_change_before_throttle_does_not_restart() {
        let (backend, log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 1_000));
        // Bucket 2 -> 0 but only 50ms after the last intensity update.
        manager.apply_cue(update(HapticTool::Pen, Some(0.1), 1_050));
        assert_eq!(log.lock().unwrap().intensity_starts.len(), 1);
    }

    #[test]
    fn pressure_bucket_change_after_throttle_restarts_with_new_intensity() {
        let (backend, log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 1_000));
        // Bucket 2 -> 0, 200ms later: restart with the light-bucket intensity
        // (0.6 floor — kept above the physical perceptibility threshold).
        manager.apply_cue(update(HapticTool::Pen, Some(0.1), 1_200));
        let log = log.lock().unwrap();
        assert_eq!(
            log.intensity_starts,
            vec![(7, HapticTool::Pen, 1.0), (7, HapticTool::Pen, 0.6)]
        );
        assert_eq!(manager.last_event(), Some("intensity_bucket_change"));
    }

    #[test]
    fn unsupported_intensity_falls_back_to_existing_continuous_feedback() {
        // supports_intensity = false: plain continuous, and pressure swings
        // must not produce any extra backend traffic.
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 1_000));
        for i in 0..50 {
            let pressure = if i % 2 == 0 { 0.1 } else { 0.9 };
            manager.apply_cue(update(HapticTool::Pen, Some(pressure), 2_000 + i * 500));
        }
        let log = log.lock().unwrap();
        assert_eq!(log.starts.len(), 1);
        assert!(log.intensity_starts.is_empty());
        assert_eq!(manager.active_count(), 1);
    }

    #[test]
    fn no_per_move_backend_spam_with_intensity_enabled() {
        let (backend, log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 0));
        // 1000 moves oscillating across buckets every sample, 5ms apart:
        // restarts are bounded by the 100ms throttle, not the move rate.
        for i in 1..=1_000u64 {
            let pressure = if i % 2 == 0 { 0.1 } else { 0.9 };
            manager.apply_cue(update(HapticTool::Pen, Some(pressure), i * 5));
        }
        let calls = log.lock().unwrap().intensity_starts.len();
        // 5 seconds of stroke / 100ms throttle = at most ~51 including begin.
        assert!(calls <= 51, "backend calls not bounded: {calls}");
        assert!(calls > 1, "throttle must still allow bucket updates");
    }

    #[test]
    fn erase_commit_pulses_only_when_actual_erase_occurs() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        // No active continuous feedback (click-only situation): pulse allowed.
        manager.apply_cue(HapticCue::EraseCommit {
            pointer: Some(PEN),
            erased_count: 0,
            timestamp: 1_000,
        });
        assert!(log.lock().unwrap().pulses.is_empty());
        manager.apply_cue(HapticCue::EraseCommit {
            pointer: Some(PEN),
            erased_count: 3,
            timestamp: 2_000,
        });
        assert_eq!(log.lock().unwrap().pulses, vec!["click"]);
        assert_eq!(manager.last_event(), Some("erase_commit"));
    }

    #[test]
    fn erase_commit_pulses_are_throttled() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        for i in 0..10 {
            manager.apply_cue(HapticCue::EraseCommit {
                pointer: Some(PEN),
                erased_count: 1,
                timestamp: 1_000 + i * 50, // 50ms apart, throttle is 150ms
            });
        }
        let pulses = log.lock().unwrap().pulses.len();
        assert!(pulses <= 4, "erase pulses not throttled: {pulses}");
    }

    #[test]
    fn erase_commit_never_interrupts_active_continuous_feedback() {
        // SimpleHaptics plays one feedback at a time: pulsing over an active
        // EraserContinuous would cut it. With continuous active, no pulse.
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Eraser));
        assert_eq!(manager.active_count(), 1);
        manager.apply_cue(HapticCue::EraseCommit {
            pointer: Some(PEN),
            erased_count: 5,
            timestamp: 9_000,
        });
        assert!(log.lock().unwrap().pulses.is_empty());
    }

    #[test]
    fn stroke_end_records_stop_reason_and_clears_state() {
        let (backend, _log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.5), 1_000));
        manager.apply_cue(HapticCue::StrokeEnd { pointer: Some(PEN) });
        assert_eq!(manager.active_count(), 0);
        assert_eq!(manager.last_event(), Some("stroke_end"));
        assert_eq!(manager.last_stop_reason(), Some("stroke end"));
        // No stale bucket: a fresh begin books a fresh intensity state.
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.5), 2_000));
        assert_eq!(manager.active_count(), 1);
    }

    #[test]
    fn noop_haptics_backend_is_noop() {
        let mut backend = NoopHapticsBackend;
        assert!(!backend.is_supported(PEN));
        assert!(!backend.detect_capabilities(PEN).supported);
        assert_eq!(
            backend.start_tool_feedback(PEN, HapticTool::Pen),
            Err(HapticsError::Unsupported)
        );
        assert_eq!(backend.stop_feedback(PEN), Ok(()));
        assert_eq!(backend.pulse_click(PEN), Ok(()));

        // Through the manager: unsupported means nothing becomes active.
        let mut manager = HapticManager::new(NoopHapticsBackend);
        manager.apply_cue(begin(HapticTool::Pen));
        assert_eq!(manager.active_count(), 0);
    }

    #[test]
    fn haptic_manager_starts_on_stroke_begin() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        assert_eq!(log.lock().unwrap().starts, vec![(7, HapticTool::Pen)]);
        assert_eq!(manager.active_count(), 1);
    }

    #[test]
    fn normal_stroke_begin_records_backend_sent_without_armed_test() {
        let (backend, _log) = ink_backend();
        let mut manager = HapticManager::new(backend);

        manager.apply_cue(begin(HapticTool::Pen));

        assert!(manager.last_backend_attempted());
        assert_eq!(manager.last_backend_result(), Some("sent"));
        assert_eq!(manager.active_count(), 1);
    }

    #[test]
    fn continuous_feedback_remains_active_until_stroke_end() {
        let (backend, _log) = ink_backend();
        let mut manager = HapticManager::new(backend);

        manager.apply_cue(begin(HapticTool::Pen));
        assert_eq!(manager.active_count(), 1);
        manager.apply_cue(update(HapticTool::Pen, None, 1));
        assert_eq!(manager.active_count(), 1);
        manager.apply_cue(HapticCue::StrokeEnd { pointer: Some(PEN) });
        assert_eq!(manager.active_count(), 0);
        assert_eq!(manager.last_stop_reason(), Some("stroke end"));
    }

    #[test]
    fn haptic_manager_does_not_restart_on_pointer_update() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        for i in 0..100 {
            manager.apply_cue(update(HapticTool::Pen, None, i));
        }
        let log = log.lock().unwrap();
        assert_eq!(log.starts.len(), 1);
        assert_eq!(log.detect_calls, 1);
    }

    #[test]
    fn haptic_manager_restarts_when_tool_changes_mid_stroke() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        // Barrel-button eraser flips the effective tool mid-stroke.
        manager.apply_cue(update(HapticTool::Eraser, None, 1));
        assert_eq!(
            log.lock().unwrap().starts,
            vec![(7, HapticTool::Pen), (7, HapticTool::Eraser)]
        );
        // EraserContinuous is the booked (actual) waveform after transition.
        assert_eq!(manager.last_event(), Some("tool_transition"));
    }

    #[test]
    fn haptic_manager_stops_on_stroke_end() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        manager.apply_cue(HapticCue::StrokeEnd { pointer: Some(PEN) });
        assert_eq!(log.lock().unwrap().stops, vec![7]);
        assert_eq!(manager.active_count(), 0);
    }

    #[test]
    fn haptic_manager_stops_on_cancel() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        manager.apply_cue(HapticCue::StrokeCancel {
            pointer: Some(PEN),
            reason: "pointer leave",
        });
        assert_eq!(log.lock().unwrap().stops, vec![7]);
        assert_eq!(manager.active_count(), 0);
        assert_eq!(manager.last_stop_reason(), Some("pointer leave"));
    }

    #[test]
    fn haptic_manager_stops_on_lost_capture() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));

        // Known pointer: stop just that pointer.
        manager.on_lost_capture(Some(PEN));
        assert_eq!(log.lock().unwrap().stops, vec![7]);
        assert_eq!(manager.active_count(), 0);

        // Unknown pointer (app deactivate): stop everything.
        manager.apply_cue(begin(HapticTool::Pen));
        manager.on_lost_capture(None);
        assert_eq!(log.lock().unwrap().stop_alls, 1);
        assert_eq!(manager.active_count(), 0);
        assert_eq!(manager.cached_capability_count(), 0);
    }

    #[test]
    fn unsupported_pen_is_cached_as_unsupported() {
        let (backend, log) = FakeBackend::new(false, vec![]);
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        manager.apply_cue(begin(HapticTool::Pen));
        manager.pulse(Some(PEN), HapticEvent::ToolSelect);
        let log = log.lock().unwrap();
        assert_eq!(log.detect_calls, 1, "unsupported result must be cached");
        assert!(log.starts.is_empty());
        assert!(log.pulses.is_empty());
        assert_eq!(manager.cached_capability_count(), 1);
    }

    #[test]
    fn tool_to_waveform_mapping_falls_back_when_unsupported() {
        let ink_only = HapticsCapabilities {
            supported: true,
            supported_waveforms: vec![HapticWaveform::InkContinuous, HapticWaveform::Click],
            ..Default::default()
        };
        assert_eq!(
            waveform_for_tool(HapticTool::Pencil, &ink_only),
            Some(HapticWaveform::InkContinuous)
        );

        let full = HapticsCapabilities {
            supported: true,
            supported_waveforms: vec![
                HapticWaveform::InkContinuous,
                HapticWaveform::PencilContinuous,
            ],
            ..Default::default()
        };
        assert_eq!(
            waveform_for_tool(HapticTool::Pencil, &full),
            Some(HapticWaveform::PencilContinuous)
        );

        let clicks_only = HapticsCapabilities {
            supported: true,
            supported_waveforms: vec![HapticWaveform::Click],
            ..Default::default()
        };
        assert_eq!(waveform_for_tool(HapticTool::Pen, &clicks_only), None);
    }

    #[test]
    fn haptics_disabled_stops_all_active_feedback() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        manager.set_enabled(false);
        assert_eq!(log.lock().unwrap().stop_alls, 1);
        assert_eq!(manager.active_count(), 0);

        // While disabled nothing starts and no capability probing happens.
        manager.apply_cue(begin(HapticTool::Pen));
        manager.pulse(Some(PEN), HapticEvent::UndoComplete);
        let log = log.lock().unwrap();
        assert_eq!(log.starts.len(), 1);
        assert_eq!(log.detect_calls, 1);
    }

    #[test]
    fn capability_cache_is_cleared_on_pointer_end() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        assert_eq!(manager.cached_capability_count(), 1);
        manager.apply_cue(HapticCue::StrokeEnd { pointer: Some(PEN) });
        assert_eq!(manager.cached_capability_count(), 0);
        manager.apply_cue(begin(HapticTool::Pen));
        assert_eq!(log.lock().unwrap().detect_calls, 2);
    }

    #[test]
    fn pulse_uses_specific_waveform_and_falls_back_to_click() {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.pulse(Some(PEN), HapticEvent::UndoComplete); // Success supported
        manager.pulse(Some(PEN), HapticEvent::SaveError); // Error not supported -> Click
        manager.pulse(None, HapticEvent::Click); // no pointer -> quiet no-op
        assert_eq!(log.lock().unwrap().pulses, vec!["success", "click"]);
    }

    #[test]
    fn backend_start_failure_leaves_no_active_feedback() {
        let (mut backend, log) = ink_backend();
        backend.fail_start = true;
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        assert_eq!(manager.active_count(), 0);
        assert!(log.lock().unwrap().starts.is_empty());
    }
}
