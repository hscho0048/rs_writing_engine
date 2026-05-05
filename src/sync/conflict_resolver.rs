use super::sync_operation::SyncOperation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConflictResolution {
    Merge,
    UseLatest,
    NeedsUserDecision,
}

pub fn resolve_conflict(_local: &SyncOperation, _remote: &SyncOperation) -> ConflictResolution {
    ConflictResolution::UseLatest
}
