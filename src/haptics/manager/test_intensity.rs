use super::super::HapticManager;
use super::support::{begin, begin_at, ink_backend, intensity_backend, update, PEN};
use crate::haptics::types::{HapticCue, HapticTool};

#[test]
fn stroke_begin_with_intensity_uses_intensity_start() {
    let (backend, log) = intensity_backend();
    let mut manager = HapticManager::new(backend);
    manager.apply_cue(begin_at(HapticTool::Pen, Some(0.9), 1_000));
    let log = log.lock().unwrap();
    // Intensity-capable pen => intensity path (not the plain path); begin
    // uses the pen's initial bucket 1 = 0.8, ignoring contact pressure.
    assert_eq!(log.intensity_starts, vec![(7, HapticTool::Pen, 0.8)]);
    assert!(log.starts.is_empty());
}

#[test]
fn pressure_changes_within_same_bucket_do_not_restart_feedback() {
    let (backend, log) = intensity_backend();
    let mut manager = HapticManager::new(backend);
    // Pen begins at bucket 1 (0.8); updates stay inside bucket 1's
    // deadband so nothing restarts, spread far past the throttle window.
    manager.apply_cue(begin_at(HapticTool::Pen, Some(0.5), 1_000));
    for i in 0..50 {
        manager.apply_cue(update(
            HapticTool::Pen,
            Some(0.4 + (i % 3) as f32 * 0.1),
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
    // Begin bucket 1 (0.8) -> pressure bucket 0, 200ms later: restart with
    // the light-bucket intensity (0.6 floor ??kept above perceptibility).
    manager.apply_cue(update(HapticTool::Pen, Some(0.1), 1_200));
    let log = log.lock().unwrap();
    assert_eq!(
        log.intensity_starts,
        vec![(7, HapticTool::Pen, 0.8), (7, HapticTool::Pen, 0.6)]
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

/// Eraser commit pulse fires only on an ACTUAL deletion, and never on top
/// of running continuous eraser feedback (which the pulse would chop).
#[test]
fn erase_commit_pulses_only_when_deletion_occurs() {
    // No deletion: no pulse.
    let (backend, log) = ink_backend();
    let mut manager = HapticManager::new(backend);
    manager.apply_cue(HapticCue::EraseCommit {
        pointer: Some(PEN),
        erased_count: 0,
        timestamp: 1_000,
    });
    assert!(log.lock().unwrap().pulses.is_empty());

    // Deletion with no active continuous feedback (click-only): allowed.
    manager.apply_cue(HapticCue::EraseCommit {
        pointer: Some(PEN),
        erased_count: 3,
        timestamp: 2_000,
    });
    assert_eq!(log.lock().unwrap().pulses, vec!["click"]);
    assert_eq!(manager.last_event(), Some("erase_commit"));

    // Deletion while continuous eraser feedback is active: routine pulse
    // skipped so the continuous texture is not chopped.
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
    assert_eq!(manager.last_backend_result(), Some("continuous_active"));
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
