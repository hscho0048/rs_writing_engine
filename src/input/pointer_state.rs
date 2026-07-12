use std::collections::HashSet;

use super::input_event::{InputEvent, InputEventType, PointerType};

#[derive(Clone, Debug, Default)]
pub struct PointerState {
    pub active_pen_pointer_id: Option<u64>,
    pub active_touch_pointer_ids: HashSet<u64>,
}

impl PointerState {
    pub fn pen_active(&self) -> bool {
        self.active_pen_pointer_id.is_some()
    }

    pub fn update(&mut self, event: &InputEvent) {
        match (&event.event_type, &event.pointer_type) {
            (InputEventType::PointerDown, PointerType::Pen) => {
                self.active_pen_pointer_id = Some(event.pointer_id);
            }
            (
                InputEventType::PointerUp
                | InputEventType::PointerCancel
                | InputEventType::PointerLeave,
                PointerType::Pen,
            ) if self.active_pen_pointer_id == Some(event.pointer_id) => {
                self.active_pen_pointer_id = None;
            }
            (InputEventType::PointerDown, PointerType::Touch) => {
                self.active_touch_pointer_ids.insert(event.pointer_id);
            }
            (
                InputEventType::PointerUp
                | InputEventType::PointerCancel
                | InputEventType::PointerLeave,
                PointerType::Touch,
            ) => {
                self.active_touch_pointer_ids.remove(&event.pointer_id);
            }
            _ => {}
        }
    }
}
