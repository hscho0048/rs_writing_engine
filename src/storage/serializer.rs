use super::document_data::DocumentData;

// Compact: this string crosses IPC (writing_engine_save_document_json); pretty-printing doubled it.
pub fn to_json(document: &DocumentData) -> Result<String, serde_json::Error> {
    serde_json::to_string(document)
}
