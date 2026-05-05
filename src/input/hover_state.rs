use serde::{Deserialize, Serialize};

use crate::geometry::Point;
use crate::tool::tool_type::ToolType;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HoverState {
    pub pointer_id: Option<u64>,
    pub page_id: Option<String>,
    pub position: Option<Point>,
    pub tool_type: Option<ToolType>,
    pub radius: f32,
}

impl HoverState {
    pub fn clear(&mut self) {
        self.pointer_id = None;
        self.page_id = None;
        self.position = None;
        self.tool_type = None;
        self.radius = 0.0;
    }
}
