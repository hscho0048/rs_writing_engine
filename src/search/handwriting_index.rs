use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::search::search_index::FoldedText;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandwritingIndexEntry {
    pub page_id: String,
    pub block_id: String,
    pub text: String,
    #[serde(default)]
    pub confidence: f32,
    pub bbox: Rect,
    pub stroke_ids: Vec<String>,
    /// `text` case-folded for search (see `FoldedText`). Never serialized.
    #[serde(skip)]
    pub folded: FoldedText,
}
