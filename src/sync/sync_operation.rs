use serde::{Deserialize, Serialize};

use crate::history::command::Command;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncOperation {
    pub operation_id: String,
    pub device_id: String,
    pub document_version: u64,
    pub page_version: u64,
    pub created_at: u64,
    pub updated_at: u64,
    pub command: Command,
}
