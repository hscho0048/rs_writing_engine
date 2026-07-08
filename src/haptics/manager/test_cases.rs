    /// RC5 regression guard: a device that plays a one-shot Click instead of
    /// the requested continuous waveform must NOT be booked as active
    /// continuous feedback - that was the "haptics started but only one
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
    fn pressure_hovering_inside_bucket_deadband_does_not_restart_feedback() {
        let (backend, log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 1_000));
        manager.apply_cue(update(HapticTool::Pen, Some(0.64), 1_200));
        assert_eq!(log.lock().unwrap().intensity_starts.len(), 1);
    }

    #[test]
    fn pressure_hovering_above_lower_bucket_deadband_does_not_restart_feedback() {
        let (backend, log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 1_000));
        manager.apply_cue(update(HapticTool::Pen, Some(0.1), 1_200));
        manager.apply_cue(update(HapticTool::Pen, Some(0.35), 1_400));
        assert_eq!(log.lock().unwrap().intensity_starts.len(), 2);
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
