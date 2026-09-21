use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeType {
    Line,
    Rectangle,
    /// Hold-to-snap only (`fit_ellipse`); the shape tool never produces it.
    Ellipse,
    /// Hold-to-snap only (`fit_triangle`): a closed loop that simplifies to
    /// exactly three corners.
    Triangle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeModel {
    pub shape_type: ShapeType,
    pub bounding_box: Rect,
    pub confidence: f32,
}
