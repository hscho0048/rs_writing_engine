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

/// Corner-count tolerance for `triangle_corners`, as a fraction of the bbox
/// diagonal: a hand-drawn edge wobbles a few percent, a real corner departs
/// the chord by far more.
const CORNER_TOLERANCE_FRACTION: f32 = 0.08;

/// The three corners of a closed loop that simplifies (Douglas–Peucker) to
/// exactly three vertices, in stroke order. `None` for anything else — a
/// rectangle keeps four, a circle keeps many, an open stroke is not a loop.
pub fn triangle_corners(points: &[StrokePoint]) -> Option<[Point; 3]> {
    if points.len() < MIN_POINTS_FOR_FIT + 1 {
        return None;
    }
    let as_points: Vec<Point> = points.iter().map(|p| Point::new(p.x, p.y)).collect();
    let bounds = Rect::from_points(&as_points);
    let diagonal = (bounds.width * bounds.width + bounds.height * bounds.height).sqrt();
    if diagonal < f32::EPSILON || !is_closed(points, diagonal) {
        return None;
    }
    let tolerance = diagonal * CORNER_TOLERANCE_FRACTION;
    // The loop's first point is not a corner in general, so split the loop at
    // the point farthest from it (always a corner for a convex shape) and
    // simplify the two halves; a mid-edge start is then dropped below as
    // collinear with its cyclic neighbours.
    let first = &points[0];
    let split = (1..points.len())
        .max_by(|&a, &b| {
            let da = (points[a].x - first.x).hypot(points[a].y - first.y);
            let db = (points[b].x - first.x).hypot(points[b].y - first.y);
            da.total_cmp(&db)
        })?;
    let mut vertices: Vec<usize> = vec![0];
    simplify_into(points, 0, split, tolerance, &mut vertices);
    vertices.push(split);
    simplify_into(points, split, points.len() - 1, tolerance, &mut vertices);
    // Cyclic collinearity pass: the start point (and the closing duplicate) sit
    // on an edge, not at a corner.
    let mut corners: Vec<usize> = Vec::new();
    for (position, &index) in vertices.iter().enumerate() {
        let prev = vertices[(position + vertices.len() - 1) % vertices.len()];
        let next = vertices[(position + 1) % vertices.len()];
        if perpendicular_distance(&points[index], &points[prev], &points[next]) >= tolerance {
            corners.push(index);
        }
    }
    if corners.len() != 3 {
        return None;
    }
    Some([
        Point::new(points[corners[0]].x, points[corners[0]].y),
        Point::new(points[corners[1]].x, points[corners[1]].y),
        Point::new(points[corners[2]].x, points[corners[2]].y),
    ])
}

/// Douglas–Peucker on `points[start..=end]`, pushing the interior vertex
/// indices it keeps (in order) onto `out`; the endpoints are the caller's.
fn simplify_into(points: &[StrokePoint], start: usize, end: usize, tolerance: f32, out: &mut Vec<usize>) {
    if end <= start + 1 {
        return;
    }
    let (farthest, distance) = (start + 1..end)
        .map(|index| (index, perpendicular_distance(&points[index], &points[start], &points[end])))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((start, 0.0));
    if distance < tolerance {
        return;
    }
    simplify_into(points, start, farthest, tolerance, out);
    out.push(farthest);
    simplify_into(points, farthest, end, tolerance, out);
}

/// 1 - (average distance of each point from the nearest triangle edge,
/// normalized by the diagonal), for a loop `triangle_corners` accepts.
pub fn fit_triangle(points: &[StrokePoint]) -> Option<ShapeModel> {
    let corners = triangle_corners(points)?;
    let as_points: Vec<Point> = points.iter().map(|p| Point::new(p.x, p.y)).collect();
    let bounds = Rect::from_points(&as_points);
    let diagonal = (bounds.width * bounds.width + bounds.height * bounds.height).sqrt();
    let edges = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| {
        (StrokePoint::new(corners[a].x, corners[a].y, 0), StrokePoint::new(corners[b].x, corners[b].y, 0))
    });
    let total: f32 = points
        .iter()
        .map(|point| {
            edges
                .iter()
                .map(|(a, b)| segment_distance(point, a, b))
                .fold(f32::MAX, f32::min)
        })
        .sum();
    Some(ShapeModel {
        shape_type: ShapeType::Triangle,
        bounding_box: bounds,
        confidence: (1.0 - total / points.len() as f32 / diagonal).clamp(0.0, 1.0),
    })
}

/// Distance from `point` to the segment a–b (not the infinite line).
fn segment_distance(point: &StrokePoint, a: &StrokePoint, b: &StrokePoint) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length_sq = dx * dx + dy * dy;
    let t = if length_sq < f32::EPSILON {
        0.0
    } else {
        (((point.x - a.x) * dx + (point.y - a.y) * dy) / length_sq).clamp(0.0, 1.0)
    };
    (point.x - (a.x + t * dx)).hypot(point.y - (a.y + t * dy))
}

/// The closed 4-point outline (corners + closing point) of a fitted triangle.
pub fn triangle_outline_points(points: &[StrokePoint], timestamp: u64) -> Option<Vec<StrokePoint>> {
    let corners = triangle_corners(points)?;
    Some(
        [corners[0], corners[1], corners[2], corners[0]]
            .into_iter()
            .map(|corner| StrokePoint::new(corner.x, corner.y, timestamp))
            .collect(),
    )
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

    /// A hand-drawn triangle: ~20 samples per edge with a 3-unit wobble, started
    /// mid-edge (so the loop's first point is not a corner) and closed a few
    /// units short of the start.
    fn wobbly_triangle(start_offset: usize) -> Vec<StrokePoint> {
        let corners = [(0.0f32, 0.0f32), (200.0, 20.0), (60.0, 160.0)];
        let mut coords = Vec::new();
        for edge in 0..3 {
            let (a, b) = (corners[edge], corners[(edge + 1) % 3]);
            for step in 0..20 {
                let t = step as f32 / 20.0;
                let wobble = ((edge * 20 + step) as f32 * 12.9898).sin() * 3.0;
                coords.push((a.0 + (b.0 - a.0) * t + wobble, a.1 + (b.1 - a.1) * t - wobble));
            }
        }
        coords.rotate_left(start_offset);
        let first = coords[0];
        coords.push((first.0 + 4.0, first.1 - 3.0));
        points_at(&coords)
    }

    #[test]
    fn a_wobbly_triangle_has_three_corners_from_any_start_point() {
        for start_offset in [0, 7, 33] {
            let points = wobbly_triangle(start_offset);
            let corners = triangle_corners(&points).unwrap_or_else(|| panic!("offset {start_offset}: corners"));
            let mut xs: Vec<f32> = corners.iter().map(|c| c.x).collect();
            xs.sort_by(f32::total_cmp);
            assert!((xs[0] - 0.0).abs() < 8.0 && (xs[1] - 60.0).abs() < 8.0 && (xs[2] - 200.0).abs() < 8.0, "offset {start_offset}: {corners:?}");
            let model = fit_triangle(&points).expect("fits");
            assert!(model.confidence >= 0.9, "offset {start_offset}: confidence {}", model.confidence);
        }
    }

    #[test]
    fn rectangles_and_circles_are_not_triangles() {
        let square = points_at(&[(0.0, 0.0), (50.0, 1.0), (100.0, 0.0), (99.0, 50.0), (100.0, 100.0), (50.0, 99.0), (0.0, 100.0), (1.0, 50.0), (2.0, 2.0)]);
        assert!(triangle_corners(&square).is_none());
        let circle: Vec<(f32, f32)> = (0..60)
            .map(|i| {
                let angle = i as f32 / 59.0 * std::f32::consts::TAU;
                (100.0 * angle.cos(), 100.0 * angle.sin())
            })
            .collect();
        assert!(triangle_corners(&points_at(&circle)).is_none());
        let open = points_at(&[(0.0, 0.0), (100.0, 0.0), (50.0, 80.0)]);
        assert!(triangle_corners(&open).is_none(), "an open stroke is not a loop");
    }
}
