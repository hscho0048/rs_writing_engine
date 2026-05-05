use super::document_data::DocumentData;

pub fn to_json(document: &DocumentData) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(document)
}
