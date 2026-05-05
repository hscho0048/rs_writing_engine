use super::document_data::DocumentData;

pub fn from_json(json: &str) -> Result<DocumentData, serde_json::Error> {
    serde_json::from_str(json)
}
