use super::input_event::{InputEvent, PointerType};

pub struct TouchBlocker;

impl TouchBlocker {
    pub fn should_block(event: &InputEvent, is_gesture_mode: bool) -> bool {
        !is_gesture_mode && matches!(&event.pointer_type, PointerType::Touch)
    }
}
