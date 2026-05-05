use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PdfPageMapping {
    pub source_pdf_id: String,
    pub pdf_page_index: usize,
    pub page_id: String,
    pub width: f32,
    pub height: f32,
    pub rotation_degrees: f32,
}
