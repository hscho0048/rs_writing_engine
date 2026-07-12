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

/// The core "why writing was never felt" regression guard: a LIGHT first
/// contact must start continuous feedback at the pen's initial bucket
/// (0.8, above the perceptibility floor), NOT the raw pressure bucket
/// (0.05 -> bucket 0) which risks reading as imperceptible.
#[test]
fn stroke_begin_with_light_pressure_starts_at_tool_initial_bucket() {
    let (backend, log) = intensity_backend();
    let mut manager = HapticManager::new(backend);
    manager.apply_cue(begin_at(HapticTool::Pen, Some(0.05), 1_000));
    assert_eq!(
        log.lock().unwrap().intensity_starts,
        vec![(7, HapticTool::Pen, 0.8)]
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
fn missing_native_pointer_is_recorded_without_backend_work() {
    let (backend, log) = ink_backend();
    let mut manager = HapticManager::new(backend);

    manager.apply_cue(HapticCue::StrokeBegin {
        pointer: None,
        tool: Some(HapticTool::Pen),
        pressure: Some(0.5),
        timestamp: 17,
    });

    let events = manager.timeline_events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event, "stroke_begin");
    assert_eq!(events[0].backend_result, Some("no_native_pointer"));
    assert!(!events[0].backend_attempted);
    assert!(log.lock().unwrap().starts.is_empty());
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
use super::super::{HapticManager, TIMELINE_CAPACITY};
use super::support::{begin, begin_at, ink_backend, intensity_backend, update, PEN};
use crate::haptics::types::{HapticCue, HapticTool};
