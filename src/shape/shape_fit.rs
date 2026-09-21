// shape_fit.rs — #7: minimal shape recognizer for the shape tool. Classifies a
// raw (pre-simplification, pre-line-collapse) captured point list as either a
// straight Line or a closed Rectangle, scored against the existing ShapeModel/
// ShapeType scaffolding (shape_model.rs). Deliberately narrow: only the two
// shapes the shape tool can currently normalize into (see
// engine::writing_engine::drawing_tool_handlers::handle_shape_event).
use crate::geometry::{Point, Rect};
use crate::stroke::stroke_builder::perpendicular_distance;
use crate::stroke::stroke_point::StrokePoint;

use super::shape_model::{ShapeModel, ShapeType};

/// Below this point count a gesture is too short to meaningfully classify
/// (also guards the chord/diagonal math below against a near-empty stroke).
const MIN_POINTS_FOR_FIT: usize = 3;
/// A stroke whose end lands within this fraction of the bounding-box diagonal
/// from its start counts as "closed" (a candidate rectangle/loop) rather than
/// an open stroke (a candidate line).
const CLOSURE_TOLERANCE_FRACTION: f32 = 0.2;

/// Classify a shape-tool gesture. Returns `None` when there are too few
/// points or the bounding box is degenerate (e.g. a stationary tap).
pub fn fit_shape(points: &[StrokePoint]) -> Option<ShapeModel> {
    if points.len() < MIN_POINTS_FOR_FIT {
        return None;
    }
    let as_points: Vec<Point> = points.iter().map(|p| Point::new(p.x, p.y)).collect();
    let bounds = Rect::from_points(&as_points);
    let diagonal = (bounds.width * bounds.width + bounds.height * bounds.height).sqrt();
    if diagonal < f32::EPSILON {
        return None;
    }

    let line_confidence = line_fit_confidence(points, diagonal);
    let rect_confidence = rectangle_fit_confidence(points, bounds, diagonal);

    if line_confidence >= rect_confidence {
        Some(ShapeModel {
            shape_type: ShapeType::Line,
            bounding_box: bounds,
            confidence: line_confidence,
        })
    } else {
        Some(ShapeModel {
            shape_type: ShapeType::Rectangle,
            bounding_box: bounds,
            confidence: rect_confidence,
        })
    }
}

/// 1 - (max perpendicular deviation from the first->last chord, normalized by
/// the bounding-box diagonal). A perfectly straight, open stroke scores near
/// 1; a stroke whose start and end coincide (a closed loop) always scores 0
/// here, deferring entirely to the rectangle score.
fn line_fit_confidence(points: &[StrokePoint], diagonal: f32) -> f32 {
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
fn rectangle_fit_confidence(points: &[StrokePoint], bounds: Rect, diagonal: f32) -> f32 {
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
fn is_closed(points: &[StrokePoint], diagonal: f32) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn points_at(coords: &[(f32, f32)]) -> Vec<StrokePoint> {
        coords
            .iter()
            .enumerate()
            .map(|(index, &(x, y))| StrokePoint::new(x, y, index as u64))
            .collect()
    }

    #[test]
    fn too_few_points_does_not_classify() {
        assert!(fit_shape(&points_at(&[(0.0, 0.0), (10.0, 10.0)])).is_none());
    }

    #[test]
    fn a_stationary_tap_does_not_classify() {
        assert!(fit_shape(&points_at(&[(5.0, 5.0), (5.0, 5.0), (5.0, 5.0)])).is_none());
    }

    #[test]
    fn a_clean_straight_stroke_classifies_as_a_high_confidence_line() {
        let coords: Vec<(f32, f32)> = (0..20).map(|i| (i as f32 * 5.0, i as f32 * 5.0)).collect();
        let model = fit_shape(&points_at(&coords)).expect("classifies");
        assert_eq!(model.shape_type, ShapeType::Line);
        assert!(model.confidence >= 0.82, "confidence was {}", model.confidence);
    }

    #[test]
    fn a_slightly_wobbly_straight_stroke_still_classifies_as_a_line() {
        // Small perpendicular jitter (+/-1 unit) on an otherwise straight 100-unit stroke.
        let coords: Vec<(f32, f32)> = (0..20)
            .map(|i| {
                let x = i as f32 * 5.0;
                let jitter = if i % 2 == 0 { 1.0 } else { -1.0 };
                (x, jitter)
            })
            .collect();
        let model = fit_shape(&points_at(&coords)).expect("classifies");
        assert_eq!(model.shape_type, ShapeType::Line);
    }

    #[test]
    fn a_clean_rectangle_outline_classifies_as_a_high_confidence_rectangle() {
        let bounds = Rect::new(0.0, 0.0, 100.0, 60.0);
        let points = rectangle_outline_points(bounds, 0);
        // Densify each edge so the fit has more than 4 samples to average over.
        let mut coords = Vec::new();
        for window in points.windows(2) {
            for step in 0..10 {
                let t = step as f32 / 10.0;
                coords.push((
                    window[0].x + (window[1].x - window[0].x) * t,
                    window[0].y + (window[1].y - window[0].y) * t,
                ));
            }
        }
        let model = fit_shape(&points_at(&coords)).expect("classifies");
        assert_eq!(model.shape_type, ShapeType::Rectangle);
        assert!(model.confidence >= 0.82, "confidence was {}", model.confidence);
    }

    #[test]
    fn a_messy_open_zigzag_does_not_classify_as_a_rectangle() {
        // Touches all four sides of its bounding box but never closes the loop.
        let coords = [
            (0.0, 0.0),
            (50.0, 60.0),
            (100.0, 0.0),
            (50.0, -60.0),
            (90.0, 30.0),
        ];
        let model = fit_shape(&points_at(&coords)).expect("classifies");
        assert_ne!(model.shape_type, ShapeType::Rectangle);
    }

    fn ellipse_coords(cx: f32, cy: f32, rx: f32, ry: f32, sweep: f32) -> Vec<(f32, f32)> {
        (0..=48)
            .map(|i| {
                let a = sweep * i as f32 / 48.0;
                (cx + rx * a.cos(), cy + ry * a.sin())
            })
            .collect()
    }

    #[test]
    fn fit_ellipse_accepts_a_circle() {
        let coords = ellipse_coords(50.0, 50.0, 40.0, 40.0, std::f32::consts::TAU);
        let model = fit_ellipse(&points_at(&coords)).expect("closed circle fits");
        assert_eq!(model.shape_type, ShapeType::Ellipse);
        assert!(model.confidence >= 0.82, "confidence was {}", model.confidence);
    }

    #[test]
    fn fit_ellipse_accepts_a_two_to_one_ellipse() {
        let coords = ellipse_coords(100.0, 50.0, 80.0, 40.0, std::f32::consts::TAU);
        let model = fit_ellipse(&points_at(&coords)).expect("closed ellipse fits");
        assert!(model.confidence >= 0.82, "confidence was {}", model.confidence);
        assert!((model.bounding_box.width - 160.0).abs() < 1.0);
        assert!((model.bounding_box.height - 80.0).abs() < 1.0);
    }

    #[test]
    fn fit_ellipse_rejects_an_open_arc() {
        let coords = ellipse_coords(50.0, 50.0, 40.0, 40.0, std::f32::consts::PI);
        assert!(fit_ellipse(&points_at(&coords)).is_none());
    }

    #[test]
    fn a_circle_scores_higher_as_an_ellipse_than_as_a_rectangle_or_line() {
        let points = points_at(&ellipse_coords(50.0, 50.0, 40.0, 40.0, std::f32::consts::TAU));
        let ellipse = fit_ellipse(&points).expect("fits").confidence;
        let other = fit_shape(&points).expect("classifies").confidence;
        assert!(ellipse > other, "ellipse {ellipse} vs line/rectangle {other}");
    }

    #[test]
    fn ellipse_outline_points_is_closed_and_inscribed() {
        let bounds = Rect::new(10.0, 20.0, 100.0, 40.0);
        let points = ellipse_outline_points(bounds, 7);
        assert_eq!(points.len(), 64);
        assert_eq!((points[0].x, points[0].y), (points[63].x, points[63].y));
        for p in &points {
            assert!(p.x >= bounds.x - 1e-3 && p.x <= bounds.right() + 1e-3);
            assert!(p.y >= bounds.y - 1e-3 && p.y <= bounds.bottom() + 1e-3);
            assert_eq!(p.timestamp, 7);
        }
    }

    #[test]
    fn rectangle_outline_points_is_closed_and_matches_bounds() {
        let bounds = Rect::new(10.0, 20.0, 30.0, 40.0);
        let points = rectangle_outline_points(bounds, 7);
        assert_eq!(points.len(), 5);
        assert_eq!((points[0].x, points[0].y), (points[4].x, points[4].y));
        let xs: Vec<f32> = points.iter().map(|p| p.x).collect();
        let ys: Vec<f32> = points.iter().map(|p| p.y).collect();
        assert_eq!(xs.iter().cloned().fold(f32::MAX, f32::min), bounds.x);
        assert_eq!(xs.iter().cloned().fold(f32::MIN, f32::max), bounds.right());
        assert_eq!(ys.iter().cloned().fold(f32::MAX, f32::min), bounds.y);
        assert_eq!(ys.iter().cloned().fold(f32::MIN, f32::max), bounds.bottom());
    }

    /// A hand-drawn circle (6-unit radial wobble on r=100) used to score ~0.95
    /// as a rectangle and out-rank the ellipse fit, so hold-to-snap turned every
    /// circle into a box. The area ratio (π/4 for a circle) now holds it under
    /// the 0.82 gate while the ellipse fit stays above it.
    #[test]
    fn a_wobbly_circle_is_not_a_rectangle_but_is_an_ellipse() {
        let wobble = |i: usize| ((i as f32 * 12.9898).sin() * 43758.5453).fract() * 12.0 - 6.0;
        let coords: Vec<(f32, f32)> = (0..80)
            .map(|i| {
                let angle = i as f32 / 79.0 * std::f32::consts::TAU;
                let radius = 100.0 + wobble(i);
                (200.0 + radius * angle.cos(), 200.0 + radius * angle.sin())
            })
            .collect();
        let points = points_at(&coords);
        let rect = fit_shape(&points).expect("closed loop classifies");
        assert_eq!(rect.shape_type, ShapeType::Rectangle);
        assert!(rect.confidence < 0.82, "rectangle confidence was {}", rect.confidence);
        let ellipse = fit_ellipse(&points).expect("closed loop fits an ellipse");
        assert!(ellipse.confidence >= 0.82, "ellipse confidence was {}", ellipse.confidence);
        // A real rectangle keeps its score: the area ratio is ~1.
        let square = points_at(&[(0.0, 0.0), (50.0, 0.0), (100.0, 0.0), (100.0, 50.0), (100.0, 100.0), (50.0, 100.0), (0.0, 100.0), (0.0, 50.0), (0.0, 0.0)]);
        assert!(fit_shape(&square).expect("classifies").confidence >= 0.95);
    }
}
