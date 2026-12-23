use super::command::Command;
use crate::stroke::stroke::Stroke;

/// Commands clone whole strokes (see `Command`), so an unbounded stack grows
/// with every stroke drawn in a session. Dropping the oldest entries only
/// limits how far back undo reaches; it cannot desync redo because the redo
/// stack is refilled from popped undo entries and is therefore never deeper
/// than the undo stack was.
const MAX_UNDO_COMMANDS: usize = 200;

/// A move (or a scale) this soon after another of the same items joins its step.
const TRANSFORM_FOLD_MS: u64 = 500;

#[derive(Clone, Debug, Default)]
pub struct UndoRedoManager {
    undo_stack: Vec<Command>,
    redo_stack: Vec<Command>,
    /// The newest undo entry belongs to the gesture in progress and may grow.
    extending: bool,
    /// When the newest undo entry is a move or scale: its timestamp and which.
    transform_at: Option<(u64, &'static str)>,
}

impl UndoRedoManager {
    pub fn record(&mut self, command: Command) {
        self.extending = false;
        self.transform_at = None;
        self.undo_stack.push(command);
        self.redo_stack.clear();
        self.trim_undo();
    }

    /// Record `commands` as one undo step: a lone command as itself, several
    /// wrapped in a `Batch`, none not at all.
    pub fn record_all(&mut self, mut commands: Vec<Command>) {
        match commands.len() {
            0 => {}
            1 => self.record(commands.pop().expect("one command")),
            _ => self.record(Command::Batch { commands }),
        }
    }

    /// Record `commands` as part of the gesture in progress: its first call
    /// pushes one `Batch`, later calls append to it, so a whole eraser drag is
    /// one undo step. `end_gesture`, any other record and undo/redo close it.
    pub(crate) fn record_gesture(&mut self, mut commands: Vec<Command>) {
        if commands.is_empty() {
            return;
        }
        if self.extending {
            if let Some(Command::Batch { commands: open }) = self.undo_stack.last_mut() {
                open.append(&mut commands);
                self.redo_stack.clear();
                return;
            }
        }
        self.record(Command::Batch { commands });
        self.extending = true;
    }

    /// The ids of the pieces the gesture in progress has cut, in the order
    /// they were sent to the host.
    pub(crate) fn gesture_pieces(&self) -> impl Iterator<Item = &str> {
        let commands = match self.undo_stack.last() {
            Some(Command::Batch { commands }) if self.extending => commands.as_slice(),
            _ => &[],
        };
        commands.iter().flat_map(|command| match command {
            Command::ReplaceStroke { replacements, .. } => replacements.as_slice(),
            _ => &[],
        })
        .map(|stroke| stroke.stroke_id.as_str())
    }

    pub(crate) fn end_gesture(&mut self) {
        self.extending = false;
        self.transform_at = None;
    }

    /// Record a move or scale of the selection. A held arrow key sends one per
    /// repeat; each would keep two full copies of every selected stroke and
    /// push older history out, so a quick follow-up only replaces the newest
    /// entry's results.
    pub(crate) fn record_transform(&mut self, commands: Vec<Command>, timestamp: u64, kind: &'static str) {
        let folded = self
            .transform_at
            .is_some_and(|(at, last)| last == kind && timestamp.saturating_sub(at) <= TRANSFORM_FOLD_MS)
            && self.undo_stack.last_mut().is_some_and(|last| fold_into(last, &commands));
        if folded {
            self.redo_stack.clear();
        } else {
            self.record_all(commands);
        }
        self.transform_at = Some((timestamp, kind));
    }

    /// Typing into a just-placed text anchor belongs to the anchor's own
    /// `AddStroke`: when that is still the newest entry and holds no text yet,
    /// put the typed stroke into it, so redo restores the words. `false` means
    /// the edit needs an entry of its own.
    pub(crate) fn amend_added_text(&mut self, typed: &Stroke) -> bool {
        match self.undo_stack.last_mut() {
            Some(Command::AddStroke { stroke, .. })
                if stroke.stroke_id == typed.stroke_id && stroke.text.is_none() =>
            {
                *stroke = typed.clone();
                self.redo_stack.clear();
                true
            }
            _ => false,
        }
    }

    pub fn pop_undo(&mut self) -> Option<Command> {
        self.extending = false;
        self.transform_at = None;
        self.undo_stack.pop()
    }

    pub fn push_redo(&mut self, command: Command) {
        self.redo_stack.push(command);
    }

    pub fn pop_redo(&mut self) -> Option<Command> {
        self.extending = false;
        self.transform_at = None;
        self.redo_stack.pop()
    }

    pub fn push_undo(&mut self, command: Command) {
        self.undo_stack.push(command);
        self.trim_undo();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn trim_undo(&mut self) {
        if self.undo_stack.len() > MAX_UNDO_COMMANDS {
            let overflow = self.undo_stack.len() - MAX_UNDO_COMMANDS;
            self.undo_stack.drain(0..overflow);
        }
    }
}

/// Moves `new`'s results into `last` when both changed the same items.
fn fold_into(last: &mut Command, new: &[Command]) -> bool {
    let old = match last {
        Command::Batch { commands } => commands.as_mut_slice(),
        single => std::slice::from_mut(single),
    };
    let same_items = old.len() == new.len()
        && old.iter().zip(new).all(|pair| match pair {
            (Command::UpdateStroke { after, .. }, Command::UpdateStroke { before, .. }) => {
                after.stroke_id == before.stroke_id
            }
            (Command::UpdateImage { after, .. }, Command::UpdateImage { before, .. }) => {
                after.image_id == before.image_id
            }
            _ => false,
        });
    if !same_items {
        return false;
    }
    for pair in old.iter_mut().zip(new) {
        match pair {
            (Command::UpdateStroke { after, .. }, Command::UpdateStroke { after: next, .. }) => {
                after.clone_from(next)
            }
            (Command::UpdateImage { after, .. }, Command::UpdateImage { after: next, .. }) => {
                after.clone_from(next)
            }
            _ => unreachable!("same_items checked the kinds"),
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> Command {
        Command::Batch {
            commands: Vec::new(),
        }
    }

    #[test]
    fn record_caps_undo_stack() {
        let mut manager = UndoRedoManager::default();
        for _ in 0..(MAX_UNDO_COMMANDS + 25) {
            manager.record(command());
        }
        assert_eq!(manager.undo_stack.len(), MAX_UNDO_COMMANDS);
        assert!(manager.can_undo());
    }

    #[test]
    fn undo_redo_round_trip_survives_cap() {
        let mut manager = UndoRedoManager::default();
        for _ in 0..(MAX_UNDO_COMMANDS + 25) {
            manager.record(command());
        }
        // Drain the full capped history into redo, then replay it back.
        let mut undone = 0;
        while let Some(entry) = manager.pop_undo() {
            manager.push_redo(entry);
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO_COMMANDS);
        while let Some(entry) = manager.pop_redo() {
            manager.push_undo(entry);
        }
        assert_eq!(manager.undo_stack.len(), MAX_UNDO_COMMANDS);
        assert!(!manager.can_redo());
    }
}
