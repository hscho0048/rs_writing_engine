use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DirtyRegion {
    pub rect: Rect,
}

impl DirtyRegion {
    pub fn new(rect: Rect) -> Self {
        Self { rect }
    }

    pub fn from_rect(rect: Rect) -> Self {
        Self::new(rect)
    }
}
