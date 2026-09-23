//! Line and rectangle scoring for the shape tool, the closed-loop test shared by the
//! other fits, and the rectangle outline. Split out of shape_fit.rs.
use crate::geometry::Rect;
use crate::stroke::stroke_builder::perpendicular_distance;
use crate::stroke::stroke_point::StrokePoint;

/// A stroke whose end lands within this fraction of the bounding-box diagonal
/// from its start counts as "closed" (a candidate rectangle/loop) rather than
/// an open stroke (a candidate line).
const CLOSURE_TOLERANCE_FRACTION: f32 = 0.2;

/// 1 - (max perpendicular deviation from the first->last chord, normalized by
/// the bounding-box diagonal). A perfectly straight, open stroke scores near
/// 1; a stroke whose start and end coincide (a closed loop) always scores 0
/// here, deferring entirely to the rectangle score.
pub(super) fn line_fit_confidence(points: &[StrokePoint], diagonal: f32) -> f32 {
    let first = &points[0];
    let last = &points[points.len() - 1];
    let chord_length_sq = (last.x - first.x).powi(2) + (last.y - first.y).powi(2);
    if chord_length_sq < f32::EPSILON {
        return 0.0;
    }
    let max_deviation = points
        .iter()
        .map(|point| perpendicular_distance(point, first, last))
        .fold(0.0f32, f32::max);
    (1.0 - max_deviation / diagonal).clamp(0.0, 1.0)
}

/// 1 - (average distance of each point from its nearest bounding-box edge,
/// normalized by the diagonal), gated on the stroke being closed (start near
/// end) — an open zig-zag that merely touches all four edges should not read
/// as a rectangle.
pub(super) fn rectangle_fit_confidence(points: &[StrokePoint], bounds: Rect, diagonal: f32) -> f32 {
    if !is_closed(points, diagonal) {
        return 0.0;
    }
    let total_edge_distance: f32 = points
        .iter()
        .map(|point| distance_to_nearest_edge(point.x, point.y, bounds))
        .sum();
    let average_edge_distance = total_edge_distance / points.len() as f32;
    let edge_score = (1.0 - average_edge_distance / diagonal).clamp(0.0, 1.0);
    // Edge distance alone cannot tell a circle from a square: a circle's points
    // sit within ~0.15 diagonals of the box everywhere, so it scored ~0.97 as a
    // rectangle and beat the ellipse fit. The enclosed area can: a rectangle
    // fills its bounding box, an ellipse only π/4 of it.
    edge_score * enclosed_area_ratio(points, bounds).clamp(0.0, 1.0)
}

/// |shoelace area of the closed polygon| / bounding-box area (0 for a
/// degenerate box). ~1 for a rectangle, ~0.785 for an ellipse.
fn enclosed_area_ratio(points: &[StrokePoint], bounds: Rect) -> f32 {
    let box_area = bounds.width * bounds.height;
    if box_area < f32::EPSILON {
        return 0.0;
    }
    let mut twice_area = 0.0f32;
    for index in 0..points.len() {
        let a = &points[index];
        let b = &points[(index + 1) % points.len()];
        twice_area += a.x * b.y - b.x * a.y;
    }
    (twice_area.abs() * 0.5) / box_area
}

/// The closure gate shared by the rectangle and ellipse fits: the stroke ends
/// within `CLOSURE_TOLERANCE_FRACTION` of the bbox diagonal from its start.
pub(super) fn is_closed(points: &[StrokePoint], diagonal: f32) -> bool {
    let first = &points[0];
    let last = &points[points.len() - 1];
    let closure_gap = ((last.x - first.x).powi(2) + (last.y - first.y).powi(2)).sqrt();
    closure_gap <= diagonal * CLOSURE_TOLERANCE_FRACTION
}

fn distance_to_nearest_edge(x: f32, y: f32, bounds: Rect) -> f32 {
    let left = (x - bounds.x).abs();
    let right = (bounds.right() - x).abs();
    let top = (y - bounds.y).abs();
    let bottom = (bounds.bottom() - y).abs();
    left.min(right).min(top).min(bottom)
}

/// Build a closed 5-point rectangle outline matching `bounds`, for normalizing
/// a rectangle-classified gesture into a clean shape. Mirrors
/// `StrokeBuilder::finish_line`'s minimalism: default pressure/tilt, one
/// shared timestamp (classification happens after PointerUp, so there is no
/// meaningful per-point timing left to preserve).
pub fn rectangle_outline_points(bounds: Rect, timestamp: u64) -> Vec<StrokePoint> {
    [
        (bounds.x, bounds.y),
        (bounds.right(), bounds.y),
        (bounds.right(), bounds.bottom()),
        (bounds.x, bounds.bottom()),
        (bounds.x, bounds.y),
    ]
    .into_iter()
    .map(|(x, y)| StrokePoint::new(x, y, timestamp))
    .collect()
}
