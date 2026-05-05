use std::collections::VecDeque;

use super::input_event::{InputEvent, InputEventType};

#[derive(Clone, Debug)]
pub struct InputCoalescer {
    max_buffered_events: usize,
    buffer: VecDeque<InputEvent>,
}

impl Default for InputCoalescer {
    fn default() -> Self {
        Self {
            max_buffered_events: 64,
            buffer: VecDeque::new(),
        }
    }
}

impl InputCoalescer {
    pub fn push(&mut self, event: InputEvent) {
        if matches!(&event.event_type, InputEventType::PointerMove) {
            self.buffer.push_back(event);
            while self.buffer.len() > self.max_buffered_events {
                self.buffer.pop_front();
            }
        } else {
            self.buffer.clear();
            self.buffer.push_back(event);
        }
    }

    pub fn drain(&mut self) -> Vec<InputEvent> {
        self.buffer.drain(..).collect()
    }
}
