use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeType {
    Line,
    Circle,
    Ellipse,
    Rectangle,
    Triangle,
    Arrow,
    Polygon,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeModel {
    pub shape_type: ShapeType,
    pub bounding_box: Rect,
    pub confidence: f32,
}
