use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::command::Command;

static OPERATION_SEQUENCE: AtomicU64 = AtomicU64::new(1);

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
    }
}
