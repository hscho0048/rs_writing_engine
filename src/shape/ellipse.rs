//! Axis-aligned ellipse fit and outline (hold-to-snap). Split out of shape_fit.rs.
use crate::geometry::{Point, Rect};
use crate::stroke::stroke_point::StrokePoint;

use super::shape_model::{ShapeModel, ShapeType};
use super::line_rect::is_closed;
use super::shape_fit::MIN_POINTS_FOR_FIT;

/// Hold-to-snap only (the shape tool never calls this): an axis-aligned
/// ellipse inscribed in the bounding box. Same closure gate as the rectangle.
/// Confidence is 1 - mean(|r_norm - 1|), where r_norm is each point's radius
/// normalized by the ellipse's semi-axes. ponytail: axis-aligned only; add
/// rotation when users ask.
pub fn fit_ellipse(points: &[StrokePoint]) -> Option<ShapeModel> {
    if points.len() < MIN_POINTS_FOR_FIT {
        return None;
    }
    let as_points: Vec<Point> = points.iter().map(|p| Point::new(p.x, p.y)).collect();
    let bounds = Rect::from_points(&as_points);
    if bounds.width < f32::EPSILON || bounds.height < f32::EPSILON {
        return None;
    }
    let diagonal = (bounds.width * bounds.width + bounds.height * bounds.height).sqrt();
    if !is_closed(points, diagonal) {
        return None;
    }
    let center = bounds.center();
    let (rx, ry) = (bounds.width / 2.0, bounds.height / 2.0);
    let total_error: f32 = points
        .iter()
        .map(|p| {
            let r = (((p.x - center.x) / rx).powi(2) + ((p.y - center.y) / ry).powi(2)).sqrt();
            (r - 1.0).abs()
        })
        .sum();
    Some(ShapeModel {
        shape_type: ShapeType::Ellipse,
        bounding_box: bounds,
        confidence: (1.0 - total_error / points.len() as f32).clamp(0.0, 1.0),
    })
}

/// 64 samples of the ellipse inscribed in `bounds`; the last repeats the first
/// (closed). One shared timestamp, like `rectangle_outline_points`.
pub fn ellipse_outline_points(bounds: Rect, timestamp: u64) -> Vec<StrokePoint> {
    const SAMPLES: usize = 64;
    let center = bounds.center();
    let (rx, ry) = (bounds.width / 2.0, bounds.height / 2.0);
    (0..SAMPLES)
        .map(|i| {
            let angle = std::f32::consts::TAU * (i % (SAMPLES - 1)) as f32 / (SAMPLES - 1) as f32;
            StrokePoint::new(
                center.x + rx * angle.cos(),
                center.y + ry * angle.sin(),
                timestamp,
            )
        })
        .collect()
}
