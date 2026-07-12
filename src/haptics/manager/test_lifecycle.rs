use super::super::HapticManager;
use super::support::{begin, ink_backend, update, FakeBackend, PEN};
use crate::haptics::null::NoopHapticsBackend;
use crate::haptics::types::{
    waveform_for_tool, HapticCue, HapticEvent, HapticTool, HapticWaveform, HapticsBackend,
    HapticsCapabilities, HapticsError,
};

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
