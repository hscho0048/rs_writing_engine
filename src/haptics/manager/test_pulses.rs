use super::super::HapticManager;
use super::support::{begin, begin_at, ink_backend, intensity_backend, update, PEN};
use crate::haptics::types::{intensity_for_bucket, HapticEvent, HapticTool};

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

/// A routine pulse (tool select, click, save success, undo/redo) must not
/// chop active continuous inking feedback: no backend call, diagnostics
/// read "continuous_active", and the continuous feedback survives.
#[test]
fn routine_pulse_is_skipped_while_continuous_feedback_is_active() {
    let (backend, log) = ink_backend();
    let mut manager = HapticManager::new(backend);
    manager.apply_cue(begin(HapticTool::Pen));
    assert_eq!(manager.active_count(), 1);
    for event in [
        HapticEvent::ToolSelect,
        HapticEvent::Click,
        HapticEvent::SaveSuccess,
        HapticEvent::UndoComplete,
        HapticEvent::RedoComplete,
    ] {
        manager.pulse(Some(PEN), event);
        assert!(
            !manager.last_backend_attempted(),
            "{event:?} attempted backend"
        );
        assert_eq!(manager.last_backend_result(), Some("continuous_active"));
    }
    assert!(log.lock().unwrap().pulses.is_empty());
    assert_eq!(manager.active_count(), 1, "continuous feedback survived");
}

/// Serious attention/failure pulses (Error / SaveError / InvalidAction)
/// are allowed to reach the backend even while continuous feedback runs.
#[test]
fn error_pulse_may_interrupt_continuous_feedback() {
    for event in [
        HapticEvent::Error,
        HapticEvent::SaveError,
        HapticEvent::InvalidAction,
    ] {
        let (backend, log) = ink_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin(HapticTool::Pen));
        manager.pulse(Some(PEN), event);
        assert!(
            manager.last_backend_attempted(),
            "{event:?} skipped backend"
        );
        assert_eq!(manager.last_backend_result(), Some("sent"));
        // Error waveform is unsupported on this pen -> Click fallback, but
        // the point is the backend pulse path WAS taken.
        assert!(!log.lock().unwrap().pulses.is_empty());
    }
}

/// One combined guard for the "bucketed AND throttled" pointer-move
/// contract: small in-bucket wiggles never call the backend; only a real
/// bucket transition past the throttle window restarts feedback.
#[test]
fn stroke_pressure_updates_remain_bucketed_and_throttled() {
    let (backend, log) = intensity_backend();
    let mut manager = HapticManager::new(backend);
    manager.apply_cue(begin_at(HapticTool::Pen, Some(0.5), 0));
    for i in 0..20 {
        // Wiggle inside bucket 1's deadband, far apart in time.
        manager.apply_cue(update(
            HapticTool::Pen,
            Some(0.45 + (i % 2) as f32 * 0.05),
            1_000 + i * 200,
        ));
    }
    assert_eq!(
        log.lock().unwrap().intensity_starts.len(),
        1,
        "in-bucket wiggles must not call the backend"
    );
    // A genuine bucket transition past the throttle window restarts once.
    manager.apply_cue(update(HapticTool::Pen, Some(0.9), 6_000));
    assert_eq!(
        log.lock().unwrap().intensity_starts.len(),
        2,
        "a real bucket transition restarts once"
    );
}

/// Pen/Pencil/Highlighter start subtle (bucket 1 = 0.8); the eraser starts
/// firmer (bucket 2 = 1.0). Every start stays above the perceptibility
/// floor (bucket 0 = 0.6), regardless of the light pen-down pressure.
#[test]
fn initial_continuous_intensity_uses_tool_policy() {
    for (tool, expected) in [
        (HapticTool::Pen, 0.8_f32),
        (HapticTool::Pencil, 0.8),
        (HapticTool::Highlighter, 0.8),
        (HapticTool::Eraser, 1.0),
    ] {
        let (backend, log) = intensity_backend();
        let mut manager = HapticManager::new(backend);
        manager.apply_cue(begin_at(tool, Some(0.02), 1_000));
        assert_eq!(
            log.lock().unwrap().intensity_starts,
            vec![(7, tool, expected)],
            "tool {tool:?}"
        );
        assert!(
            expected >= intensity_for_bucket(0),
            "start must respect the perceptibility floor"
        );
    }
}
