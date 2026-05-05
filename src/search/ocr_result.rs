use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OcrResult {
    pub page_id: String,
    pub block_id: String,
    pub text: String,
    pub confidence: f32,
    pub bbox: Rect,
    pub stroke_ids: Vec<String>,
}
