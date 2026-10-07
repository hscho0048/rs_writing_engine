use super::command::Command;

/// Commands clone whole strokes (see `Command`), so an unbounded stack grows
/// with every stroke drawn in a session. Dropping the oldest entries only
/// limits how far back undo reaches; it cannot desync redo because the redo
/// stack is refilled from popped undo entries and is therefore never deeper
/// than the undo stack was.
const MAX_UNDO_COMMANDS: usize = 200;

#[derive(Clone, Debug, Default)]
pub struct UndoRedoManager {
    undo_stack: Vec<Command>,
    redo_stack: Vec<Command>,
}

impl UndoRedoManager {
    pub fn record(&mut self, command: Command) {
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

    pub fn pop_undo(&mut self) -> Option<Command> {
        self.undo_stack.pop()
    }

    pub fn push_redo(&mut self, command: Command) {
        self.redo_stack.push(command);
    }

    pub fn pop_redo(&mut self) -> Option<Command> {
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
