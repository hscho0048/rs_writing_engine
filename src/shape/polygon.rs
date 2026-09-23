//! Polygon corners (Douglas–Peucker), polygon/star classification and outline
//! (hold-to-snap). Split out of shape_fit.rs.
use crate::geometry::{Point, Rect};
use crate::stroke::stroke_builder::perpendicular_distance;
use crate::stroke::stroke_point::StrokePoint;

use super::shape_model::{ShapeModel, ShapeType};
use super::line_rect::is_closed;
use super::shape_fit::MIN_POINTS_FOR_FIT;

/// Corner-count tolerance for `polygon_corners`, as a fraction of the bbox
/// diagonal: a hand-drawn edge wobbles a few percent, a real corner departs
/// the chord by far more.
const CORNER_TOLERANCE_FRACTION: f32 = 0.08;

/// The corners of a closed loop after Douglas–Peucker simplification, in
/// stroke order (at least three). `None` for an open stroke or a degenerate
/// box. A circle keeps many corners; `fit_polygon` decides what counts.
pub fn polygon_corners(points: &[StrokePoint]) -> Option<Vec<Point>> {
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
    // The stroke's first point is not a corner in general, and a chord that
    // ends at a mid-edge start cuts off the corner beside it (a sharp star tip
    // 12 units past the start sat ~7 units from that chord and vanished). So
    // rotate the loop to start at a real corner — the point farthest from the
    // first sample — and simplify from there, splitting again at the point
    // farthest from that anchor.
    let first = &points[0];
    let anchor = farthest_from(points, first);
    let looped: Vec<StrokePoint> = points[anchor..]
        .iter()
        .chain(points[..anchor].iter())
        .cloned()
        .collect();
    let points = looped.as_slice();
    let split = farthest_from(points, &points[0]);
    let mut vertices: Vec<usize> = vec![0];
    simplify_into(points, 0, split, tolerance, &mut vertices);
    vertices.push(split);
    simplify_into(points, split, points.len() - 1, tolerance, &mut vertices);
    // Cyclic collinearity pass for hand wobble: removed one at a time,
    // flattest first, re-testing against the surviving neighbours.
    let mut corners = vertices;
    loop {
        if corners.len() < 3 {
            return None;
        }
        let flattest = (0..corners.len())
            .map(|position| {
                let prev = corners[(position + corners.len() - 1) % corners.len()];
                let next = corners[(position + 1) % corners.len()];
                (position, perpendicular_distance(&points[corners[position]], &points[prev], &points[next]))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        if flattest.1 >= tolerance {
            break;
        }
        corners.remove(flattest.0);
    }
    Some(
        corners
            .iter()
            .map(|&index| Point::new(points[index].x, points[index].y))
            .collect(),
    )
}

/// Index of the point farthest from `origin` (0 for a single point).
fn farthest_from(points: &[StrokePoint], origin: &StrokePoint) -> usize {
    (0..points.len())
        .max_by(|&a, &b| {
            let da = (points[a].x - origin.x).hypot(points[a].y - origin.y);
            let db = (points[b].x - origin.x).hypot(points[b].y - origin.y);
            da.total_cmp(&db)
        })
        .unwrap_or(0)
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

/// A pentagram's corners turn by 144°, a pentagon's by 72°: past this turn a
/// five-corner loop is a star, not a pentagon (which does not snap).
const STAR_MIN_TURN_COS: f32 = -0.342; // cos(110°)

/// Which polygon a corner list is, by count: 3 → triangle, 6 → hexagon,
/// 10 → star outline, 5 → one-stroke pentagram when every corner is sharp,
/// otherwise a pentagon.
fn polygon_type(corners: &[Point]) -> Option<ShapeType> {
    match corners.len() {
        3 => Some(ShapeType::Triangle),
        6 => Some(ShapeType::Hexagon),
        10 => Some(ShapeType::Star),
        5 => {
            let sharp = (0..5).all(|index| {
                let prev = corners[(index + 4) % 5];
                let here = corners[index];
                let next = corners[(index + 1) % 5];
                let (ix, iy) = (here.x - prev.x, here.y - prev.y);
                let (ox, oy) = (next.x - here.x, next.y - here.y);
                let lengths = ix.hypot(iy) * ox.hypot(oy);
                lengths > f32::EPSILON && (ix * ox + iy * oy) / lengths < STAR_MIN_TURN_COS
            });
            Some(if sharp { ShapeType::Star } else { ShapeType::Pentagon })
        }
        _ => None,
    }
}

/// Triangle / hexagon / star: 1 - (average distance of each point from the
/// nearest polygon edge, normalized by the diagonal), for a loop whose corner
/// count `polygon_type` accepts.
pub fn fit_polygon(points: &[StrokePoint]) -> Option<ShapeModel> {
    let corners = polygon_corners(points)?;
    let shape_type = polygon_type(&corners)?;
    let as_points: Vec<Point> = points.iter().map(|p| Point::new(p.x, p.y)).collect();
    let bounds = Rect::from_points(&as_points);
    let diagonal = (bounds.width * bounds.width + bounds.height * bounds.height).sqrt();
    let edges: Vec<(StrokePoint, StrokePoint)> = (0..corners.len())
        .map(|index| {
            let (a, b) = (corners[index], corners[(index + 1) % corners.len()]);
            (StrokePoint::new(a.x, a.y, 0), StrokePoint::new(b.x, b.y, 0))
        })
        .collect();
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
        shape_type,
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

/// The closed outline (corners + closing point) of a fitted polygon, in the
/// drawn order — so a one-stroke pentagram keeps its crossing edges.
pub fn polygon_outline_points(points: &[StrokePoint], timestamp: u64) -> Option<Vec<StrokePoint>> {
    let corners = polygon_corners(points)?;
    polygon_type(&corners)?;
    Some(
        corners
            .iter()
            .chain(std::iter::once(&corners[0]))
            .map(|corner| StrokePoint::new(corner.x, corner.y, timestamp))
            .collect(),
    )
}
