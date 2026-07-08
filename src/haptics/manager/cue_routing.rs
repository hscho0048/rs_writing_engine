impl<B: HapticsBackend> HapticManager<B> {
    /// Apply a stroke-lifecycle cue extracted from an input event. This is
    /// the only entry point on the pointer path. Deterministic state machine:
    /// begin starts continuous feedback (with an intensity bucket when the
    /// pen supports intensity); update reacts ONLY to a tool change or a
    /// throttled intensity-bucket change - never per sample; erase-commit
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
                        let next = intensity_bucket(pressure, Some(current));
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

}
