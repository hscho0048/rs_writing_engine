use std::collections::HashSet;

use super::input_event::{InputEvent, InputEventType, PointerType};

#[derive(Clone, Debug, Default)]
pub struct PointerState {
    pub active_pen_pointer_id: Option<u64>,
    pub active_touch_pointer_ids: HashSet<u64>,
    /// Timestamp of the last pen lift, for the temporal palm gate in
    /// `TouchBlocker`. The engine sees a timestamp on every event, so it can
    /// answer "is this touch too soon after a pen-up" itself instead of the host
    /// keeping a parallel clock (v2-3).
    pub last_pen_up_ms: Option<u64>,
}

impl PointerState {
    pub fn pen_active(&self) -> bool {
        self.active_pen_pointer_id.is_some()
    }

    /// Milliseconds since the pen last lifted, or `None` if it never has (or the
    /// clock ran backwards, which a host replaying events can do).
    pub fn since_pen_up(&self, now_ms: u64) -> Option<u64> {
        self.last_pen_up_ms
            .filter(|last| now_ms >= *last)
            .map(|last| now_ms - last)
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
                self.last_pen_up_ms = Some(event.timestamp);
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
