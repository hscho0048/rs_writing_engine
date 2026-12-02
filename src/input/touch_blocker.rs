use super::input_event::{InputEvent, PointerType};
use super::pointer_state::PointerState;

pub struct TouchBlocker;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputDisposition {
    Draw,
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
        // Match frontend PALM_CONTACT_PX (64.0): Windows touchscreens report
        // ~38px+ for a normal fingertip, so 32.0 misclassified finger strokes as palms.
        const PALM_CONTACT_THRESHOLD: f32 = 64.0;

        event
            .contact_width
            .is_some_and(|width| width >= PALM_CONTACT_THRESHOLD)
            || event
                .contact_height
                .is_some_and(|height| height >= PALM_CONTACT_THRESHOLD)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::input_event::InputEventType;

    fn touch_event_with_size(width: f32, height: f32) -> InputEvent {
        let mut event = InputEvent::new(
            InputEventType::PointerDown,
            "doc",
            "page",
            1,
            PointerType::Touch,
            10.0,
            20.0,
            1_000,
        );
        event.allow_touch_drawing = true;
        event.is_primary = true;
        event.contact_width = Some(width);
        event.contact_height = Some(height);
        event
    }

    #[test]
    fn fingertip_sized_touch_draws_while_palm_sized_is_blocked() {
        let state = PointerState::default();
        assert_eq!(
            TouchBlocker::classify(&touch_event_with_size(40.0, 40.0), &state, 200),
            InputDisposition::Draw
        );
        assert_eq!(
            TouchBlocker::classify(&touch_event_with_size(64.0, 40.0), &state, 200),
            InputDisposition::Palm
        );
    }
}
