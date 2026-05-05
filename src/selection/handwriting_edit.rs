use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandwritingGroup {
    pub group_id: String,
    pub stroke_ids: Vec<String>,
    pub bounding_box: Rect,
}
