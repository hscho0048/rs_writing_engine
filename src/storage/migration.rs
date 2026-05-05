use super::document_data::DocumentData;

pub const CURRENT_STORAGE_VERSION: &str = "1.0.0";

pub fn migrate_to_current(mut document: DocumentData) -> DocumentData {
    document.storage_version = CURRENT_STORAGE_VERSION.to_string();
    document
}
