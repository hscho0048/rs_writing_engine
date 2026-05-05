use super::command::Command;

#[derive(Clone, Debug, Default)]
pub struct UndoRedoManager {
    undo_stack: Vec<Command>,
    redo_stack: Vec<Command>,
}

impl UndoRedoManager {
    pub fn record(&mut self, command: Command) {
        self.undo_stack.push(command);
        self.redo_stack.clear();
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
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}
