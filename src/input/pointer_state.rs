use std::collections::HashSet;

use super::input_event::{InputEvent, InputEventType, PointerType};

/// How long a pen may go without any event before it stops counting as down.
///
/// A pen that is down but held still sends nothing, so this has to be long
/// enough to outlast a pause mid-word. It is a recovery valve, not a gate: the
/// normal path is a pointer up. It matters because "pen is down" suppresses ALL
/// touch input, so a down whose up never arrives kills touch for the rest of the
/// session. That is reachable — the Windows overlay can take ownership of the
/// pen mid-contact, after which the browser's up for that contact is never sent
/// to the engine and the ids no longer match either.
const PEN_CONTACT_TIMEOUT_MS: u64 = 5_000;

#[derive(Clone, Debug, Default)]
pub struct PointerState {
    pub active_pen_pointer_id: Option<u64>,
    pub active_touch_pointer_ids: HashSet<u64>,
    /// Timestamp of the last pen lift, for the temporal palm gate in
    /// `TouchBlocker`. The engine sees a timestamp on every event, so it can
    /// answer "is this touch too soon after a pen-up" itself instead of the host
    /// keeping a parallel clock (v2-3).
    pub last_pen_up_ms: Option<u64>,
    /// Timestamp of the most recent event from the pen, of any kind. Used to
    /// expire a contact whose up never arrived — see [`PEN_CONTACT_TIMEOUT_MS`].
    pub last_pen_event_ms: Option<u64>,
}

impl PointerState {
    /// Whether a pen is down at all, ignoring staleness. Prefer
    /// [`PointerState::pen_active_at`] when a timestamp is available.
    pub fn pen_active(&self) -> bool {
        self.active_pen_pointer_id.is_some()
    }

    /// Whether a pen should be treated as down at `now_ms`. A contact that has
    /// produced no event for [`PEN_CONTACT_TIMEOUT_MS`] has been abandoned (its
    /// up was lost, or another input path took the pen over), and holding it
    /// forever would leave touch input dead for the rest of the session.
    pub fn pen_active_at(&self, now_ms: u64) -> bool {
        if !self.pen_active() {
            return false;
        }
        match self.last_pen_event_ms {
            // Clock went backwards (a host replaying events): trust the contact
            // rather than expiring it on a timestamp we cannot reason about.
            Some(last) if now_ms > last => now_ms - last < PEN_CONTACT_TIMEOUT_MS,
            _ => true,
        }
    }

    /// Milliseconds since the pen last lifted, or `None` if it never has (or the
    /// clock ran backwards, which a host replaying events can do).
    pub fn since_pen_up(&self, now_ms: u64) -> Option<u64> {
        self.last_pen_up_ms
            .filter(|last| now_ms >= *last)
            .map(|last| now_ms - last)
    }

    pub fn update(&mut self, event: &InputEvent) {
        if matches!(event.pointer_type, PointerType::Pen) {
            self.last_pen_event_ms = Some(event.timestamp);
        }
        match (&event.event_type, &event.pointer_type) {
            (InputEventType::PointerDown, PointerType::Pen) => {
                self.active_pen_pointer_id = Some(event.pointer_id);
            }
            // Any pen lift ends the contact, even one whose id does not match the
            // down's. The engine tracks a single pen, and the two input paths into
            // it do not share an id space — the Windows overlay offsets its
            // pointer ids — so requiring a match meant a contact that started on
            // one path and ended on the other was never cleared, and every touch
            // after it was rejected as palm for the rest of the session.
            (
                InputEventType::PointerUp
                | InputEventType::PointerCancel
                | InputEventType::PointerLeave,
                PointerType::Pen,
            ) if self.pen_active() => {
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
