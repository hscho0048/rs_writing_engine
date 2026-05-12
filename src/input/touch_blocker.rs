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
    pub fn should_block(event: &InputEvent, is_gesture_mode: bool) -> bool {
        matches!(
            Self::classify(event, &PointerState::default(), is_gesture_mode),
            InputDisposition::Palm | InputDisposition::NonPrimaryTouch
        )
    }

    pub fn classify(
        event: &InputEvent,
        pointer_state: &PointerState,
        is_gesture_mode: bool,
    ) -> InputDisposition {
        if !matches!(&event.pointer_type, PointerType::Touch) {
            return InputDisposition::Draw;
        }

        if pointer_state.pen_active() || Self::looks_like_palm(event) {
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
