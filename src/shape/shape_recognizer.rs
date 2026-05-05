use crate::geometry::Point;
use crate::stroke::stroke::Stroke;

use super::shape_model::{ShapeModel, ShapeType};

pub fn recognize_shape(stroke: &Stroke) -> Option<ShapeModel> {
    if stroke.points.len() < 2 {
        return None;
    }

    let first = stroke.points.first().unwrap();
    let last = stroke.points.last().unwrap();
    let start = Point::new(first.x, first.y);
    let end = Point::new(last.x, last.y);
    let end_to_end = start.distance_to(end);
    let diagonal = Point::new(stroke.bounding_box.x, stroke.bounding_box.y).distance_to(
        Point::new(stroke.bounding_box.right(), stroke.bounding_box.bottom()),
    );

    if diagonal > 0.0 && end_to_end / diagonal > 0.85 {
        return Some(ShapeModel {
            shape_type: ShapeType::Line,
            bounding_box: stroke.bounding_box,
            confidence: 0.9,
        });
    }

    None
}
