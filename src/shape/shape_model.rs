use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeType {
    Line,
    Rectangle,
    /// Hold-to-snap only (`fit_ellipse`); the shape tool never produces it.
    Ellipse,
    /// Hold-to-snap only (`fit_polygon`): a closed loop that simplifies to
    /// exactly three corners.
    Triangle,
    /// Hold-to-snap only (`fit_polygon`): five gentle corners.
    Pentagon,
    /// Hold-to-snap only (`fit_polygon`): six corners.
    Hexagon,
    /// Hold-to-snap only (`fit_polygon`): a one-stroke pentagram (five sharp
    /// corners) or a ten-corner star outline.
    Star,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeModel {
    pub shape_type: ShapeType,
    pub bounding_box: Rect,
    pub confidence: f32,
}
