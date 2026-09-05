use super::input_event::{InputEvent, PointerType};
use super::pointer_state::PointerState;

pub struct TouchBlocker;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputDisposition {
    Draw,
    Gesture,
    Palm,
    NonPrimaryTouch,
}

impl TouchBlocker {
    /// `palm_rejection_ms` is the window after a pen lift during which a LONE
    /// touch is treated as the writer's hand settling back onto the page rather
    /// than as input. 0 disables it. It is a per-device preference the host
    /// pushes once (`WritingEngine::set_palm_rejection_ms`), not per event.
    pub fn classify(
        event: &InputEvent,
        pointer_state: &PointerState,
        is_gesture_mode: bool,
        palm_rejection_ms: u32,
    ) -> InputDisposition {
        if !matches!(&event.pointer_type, PointerType::Touch) {
            return InputDisposition::Draw;
        }

        if pointer_state.pen_active_at(event.timestamp) || Self::looks_like_palm(event) {
            return InputDisposition::Palm;
        }

        if Self::lands_in_palm_window(event, pointer_state, palm_rejection_ms) {
            return InputDisposition::Palm;
        }

        if event.allow_touch_drawing && event.is_primary {
            return InputDisposition::Draw;
        }

        if is_gesture_mode {
            return InputDisposition::Gesture;
        }

        if !event.is_primary {
            return InputDisposition::NonPrimaryTouch;
        }

        InputDisposition::Palm
    }

    /// A second finger already down is an intentional multi-touch gesture
    /// (pan/zoom), never a palm — it is let through even right after a pen lift.
    /// That is what makes the window safe to make generous: only a LONE finger
    /// arriving too soon after the pen is suppressed. Half-open, so a touch
    /// exactly `palm_rejection_ms` later is already allowed.
    fn lands_in_palm_window(
        event: &InputEvent,
        pointer_state: &PointerState,
        palm_rejection_ms: u32,
    ) -> bool {
        if palm_rejection_ms == 0 || !event.is_primary {
            return false;
        }
        pointer_state
            .since_pen_up(event.timestamp)
            .is_some_and(|since| since < u64::from(palm_rejection_ms))
    }

    fn looks_like_palm(event: &InputEvent) -> bool {
        const PALM_CONTACT_THRESHOLD: f32 = 32.0;

        event
            .contact_width
            .is_some_and(|width| width >= PALM_CONTACT_THRESHOLD)
            || event
                .contact_height
                .is_some_and(|height| height >= PALM_CONTACT_THRESHOLD)
    }
}
