use std::collections::HashMap;

use super::{HapticManager, HapticTimelineEvent, HapticsSettings, TIMELINE_CAPACITY};
use crate::haptics::types::HapticsBackend;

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

    pub(super) fn push_timeline_entry(&mut self, mut entry: HapticTimelineEvent) {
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
}
