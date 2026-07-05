use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::command::Command;

static OPERATION_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Upper bound on retained operations.
///
/// Dropping the oldest entries is safe because nothing ever reads them back:
/// - `OperationLog` lives only on `WritingEngine`, which is `Debug`-only (NOT
///   `Serialize`), so it is never part of persisted `DocumentData` or any save
///   payload — `save_document_json` serializes the document, not the log.
/// - No FFI/Tauri/wasm/flutter export reads `operations`, and the `sync` module
///   does not touch this log; undo/redo uses a separate `UndoRedoManager` stack.
/// - The log is append-only (`push` is the only mutator) and is never replayed.
///
/// So bounding it only caps memory for long-lived documents. Covered by the drain
/// tests in `tests/engine_smoke.rs`.
const MAX_OPERATIONS: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    pub operation_id: String,
    pub device_id: Option<String>,
    pub timestamp: u64,
    pub command: Command,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OperationLog {
    pub operations: Vec<Operation>,
}

impl OperationLog {
    pub fn push(&mut self, command: Command, timestamp: u64) {
        let id = OPERATION_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        self.operations.push(Operation {
            operation_id: format!("operation_{id:016}"),
            device_id: None,
            timestamp,
            command,
        });
        if self.operations.len() > MAX_OPERATIONS {
            let overflow = self.operations.len() - MAX_OPERATIONS;
            self.operations.drain(0..overflow);
        }
    }
}
