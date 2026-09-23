//! Scribble-to-erase detection, run once on a stroke's raw builder points at
//! pen-up. See `docs/superpowers/specs/2026-09-scribble-erase-design.md`.

use crate::eraser::eraser_engine::EraserEngine;
use crate::eraser::hit_test::sample_eraser_path;
use crate::geometry::{Point, Rect};
use crate::storage::page_data::PageData;
use crate::stroke::stroke_point::StrokePoint;
use crate::tool::tool_type::ToolType;

/// Thresholds are spelled out verbatim in the plan's Global Constraints; they
/// are not tunable at runtime.
const MIN_POINTS: usize = 8;
const MIN_DIAGONAL: f32 = 8.0;
const PATH_LENGTH_RATIO: f32 = 5.0;
const MIN_REVERSALS: usize = 4;
const CONTAINMENT_RATIO: f32 = 0.6;

/// Does this pen-up gesture look like a scribble (fast zig-zag) rather than
/// ordinary ink? All of: enough points, a non-degenerate bbox, a path that
/// retraces itself several times over, and enough principal-axis reversals.
pub fn is_scribble(points: &[StrokePoint]) -> bool {
    if points.len() < MIN_POINTS {
        return false;
    }

    let pts: Vec<Point> = points.iter().map(|p| Point::new(p.x, p.y)).collect();
    let bbox = Rect::from_points(&pts);
    let diagonal = (bbox.width * bbox.width + bbox.height * bbox.height).sqrt();
    if diagonal < MIN_DIAGONAL {
        return false;
    }

    let path_length: f32 = pts
        .windows(2)
        .map(|pair| pair[0].distance_to(pair[1]))
        .sum();
    if path_length < PATH_LENGTH_RATIO * diagonal {
        return false;
    }

    principal_axis_reversals(&pts) >= MIN_REVERSALS
}

/// Reversal count along the point cloud's major eigenvector (the PCA angle
/// formula from the spec), counted with hysteresis so tremor and cursive
/// back-strokes don't register as turns.
fn principal_axis_reversals(points: &[Point]) -> usize {
    let n = points.len() as f32;
    let mean_x = points.iter().map(|p| p.x).sum::<f32>() / n;
    let mean_y = points.iter().map(|p| p.y).sum::<f32>() / n;

    let (mut cov_xx, mut cov_yy, mut cov_xy) = (0.0f32, 0.0f32, 0.0f32);
    for p in points {
        let dx = p.x - mean_x;
        let dy = p.y - mean_y;
        cov_xx += dx * dx;
        cov_yy += dy * dy;
        cov_xy += dx * dy;
    }
    cov_xx /= n;
    cov_yy /= n;
    cov_xy /= n;

    let angle = (2.0 * cov_xy).atan2(cov_xx - cov_yy) / 2.0;
    let (axis_x, axis_y) = (angle.cos(), angle.sin());

    let projections: Vec<f32> = points
        .iter()
        .map(|p| (p.x - mean_x) * axis_x + (p.y - mean_y) * axis_y)
        .collect();

    let min_proj = projections.iter().cloned().fold(f32::MAX, f32::min);
    let max_proj = projections.iter().cloned().fold(f32::MIN, f32::max);
    let hysteresis = (2.0f32).max(0.15 * (max_proj - min_proj));

    let mut reversals = 0usize;
    let mut trend: i8 = 0; // 0 = undetermined, 1 = rising, -1 = falling
    let mut extreme = projections[0];
    for &proj in &projections[1..] {
        match trend {
            1 => {
                if proj > extreme {
                    extreme = proj;
                } else if extreme - proj > hysteresis {
                    reversals += 1;
                    trend = -1;
                    extreme = proj;
                }
            }
            -1 => {
                if proj < extreme {
                    extreme = proj;
                } else if proj - extreme > hysteresis {
                    reversals += 1;
                    trend = 1;
                    extreme = proj;
                }
            }
            _ => {
                if proj - extreme > hysteresis {
                    trend = 1;
                    extreme = proj;
                } else if extreme - proj > hysteresis {
                    trend = -1;
                    extreme = proj;
                }
            }
        }
    }
    reversals
}

/// Committed strokes on `page` that a scribble drawn along `points` (with the
/// scribble's own stroke `width`) covers: the scribble path touches the
/// stroke (via the shared eraser hit-test, densified the same way the stroke
/// eraser densifies pointer hops) AND at least `CONTAINMENT_RATIO` of the
/// stroke's own bbox area lies inside the scribble's bbox. The containment
/// half is the false-positive budget: zig-zag shading inside an outline
/// touches the outline but doesn't come close to containing its (much
/// bigger) bbox, so the outline is never a target.
///
/// Returned as ascending indices into `page.strokes`: the caller deletes them
/// from this same page next, by index, without cloning or looking them up.
pub fn scribble_targets(page: &PageData, points: &[StrokePoint], width: f32) -> Vec<usize> {
    if points.len() < 2 {
        return Vec::new();
    }

    let radius = width / 2.0 + 2.0;
    let mut centers = Vec::new();
    for pair in points.windows(2) {
        let prev = Point::new(pair[0].x, pair[0].y);
        let cur = Point::new(pair[1].x, pair[1].y);
        centers.extend(sample_eraser_path(prev, cur, radius));
    }
    if centers.is_empty() {
        return Vec::new();
    }

    let scribble_points: Vec<Point> = points.iter().map(|p| Point::new(p.x, p.y)).collect();
    let scribble_bbox = Rect::from_points(&scribble_points);

    let eraser = EraserEngine { radius };
    eraser
        .hit_indices_along_path(page, &centers)
        .into_iter()
        .filter(|&index| !matches!(page.strokes[index].tool_type, ToolType::Text))
        .filter(|&index| is_contained(&page.strokes[index].bounding_box, &scribble_bbox))
        .collect()
}

/// `stroke_bbox` counts as covered when `CONTAINMENT_RATIO` of its area lies
/// inside `scribble_bbox`. A zero-area bbox (a dot) has no ratio to compute,
/// so it counts as covered exactly when its point lies inside the scribble.
fn is_contained(stroke_bbox: &Rect, scribble_bbox: &Rect) -> bool {
    let area = stroke_bbox.width * stroke_bbox.height;
    if area <= f32::EPSILON {
        return scribble_bbox.contains_point(stroke_bbox.center());
    }
    intersection_area(stroke_bbox, scribble_bbox) / area >= CONTAINMENT_RATIO
}

fn intersection_area(a: &Rect, b: &Rect) -> f32 {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = a.right().min(b.right());
    let bottom = a.bottom().min(b.bottom());
    if right <= left || bottom <= top {
        return 0.0;
    }
    (right - left) * (bottom - top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    /// A zig-zag built from explicit vertices, densified to ~`spacing`-unit
    /// steps and stamped 4 ms apart — the shape TDD needs `is_scribble` to
    /// recognize (see the plan's Task 1, Step 1).
    fn zigzag(
        legs: usize,
        leg_width: f32,
        drift_per_leg: f32,
        spacing: f32,
        scale: f32,
    ) -> Vec<StrokePoint> {
        let mut vertices = vec![(0.0f32, 0.0f32)];
        let mut x = 0.0f32;
        for i in 0..legs {
            let y = if i % 2 == 0 { leg_width } else { 0.0 };
            x += drift_per_leg;
            vertices.push((x, y));
        }
        densify(&vertices, spacing, scale)
    }

    fn densify(vertices: &[(f32, f32)], spacing: f32, scale: f32) -> Vec<StrokePoint> {
        let mut points = Vec::new();
        let mut ts = 0u64;
        for pair in vertices.windows(2) {
            let (x0, y0) = pair[0];
            let (x1, y1) = pair[1];
            let dist = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
            let steps = (dist / spacing).round().max(1.0) as usize;
            for s in 0..steps {
                let t = s as f32 / steps as f32;
                let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
                points.push(StrokePoint::new(x * scale, y * scale, ts));
                ts += 4;
            }
        }
        let last = *vertices.last().unwrap();
        points.push(StrokePoint::new(last.0 * scale, last.1 * scale, ts));
        points
    }

    fn straight_line(length: f32, samples: usize) -> Vec<StrokePoint> {
        (0..samples)
            .map(|i| {
                let t = i as f32 / (samples - 1) as f32;
                StrokePoint::new(t * length, 0.0, i as u64 * 4)
            })
            .collect()
    }

    fn circle(radius: f32, samples: usize) -> Vec<StrokePoint> {
        (0..samples)
            .map(|i| {
                let theta = 2.0 * PI * i as f32 / samples as f32;
                StrokePoint::new(radius * theta.cos(), radius * theta.sin(), i as u64 * 4)
            })
            .collect()
    }

    /// A forward-moving arch sequence ("mmmm"): the pen drifts steadily along
    /// x while tracing humps in y. Real cursive never backtracks along its
    /// own writing direction, so the principal-axis projection (~x, since x's
    /// range dwarfs y's) is close to monotonic — the hysteresis reversal count
    /// stays low even though the path itself is long and wiggly.
    fn cursive_mmmm(humps: usize, width: f32, amplitude: f32, samples: usize) -> Vec<StrokePoint> {
        (0..samples)
            .map(|i| {
                let t = i as f32 / (samples - 1) as f32;
                let x = t * width;
                let y = amplitude * (2.0 * PI * humps as f32 * t).sin();
                StrokePoint::new(x, y, i as u64 * 4)
            })
            .collect()
    }

    /// A near-straight line with a small perpendicular wobble — a slow,
    /// unsteady hand, not a scribble.
    fn slow_tremor(length: f32, wobble: f32, samples: usize) -> Vec<StrokePoint> {
        (0..samples)
            .map(|i| {
                let t = i as f32 / (samples - 1) as f32;
                let x = t * length;
                let y = wobble * (i as f32 * 1.7).sin();
                StrokePoint::new(x, y, i as u64 * 4)
            })
            .collect()
    }

    #[test]
    fn zigzag_is_a_scribble() {
        let points = zigzag(10, 60.0, 3.0, 3.0, 1.0);
        assert!(points.len() >= MIN_POINTS);
        assert!(is_scribble(&points));
    }

    #[test]
    fn straight_line_is_not_a_scribble() {
        assert!(!is_scribble(&straight_line(200.0, 40)));
    }

    #[test]
    fn circle_is_not_a_scribble() {
        assert!(!is_scribble(&circle(50.0, 40)));
    }

    #[test]
    fn cursive_mmmm_is_not_a_scribble() {
        assert!(!is_scribble(&cursive_mmmm(8, 160.0, 25.0, 160)));
    }

    #[test]
    fn slow_tremor_is_not_a_scribble() {
        assert!(!is_scribble(&slow_tremor(60.0, 0.6, 40)));
    }

    #[test]
    fn degenerate_zigzag_is_not_a_scribble() {
        // Same shape as `zigzag_is_a_scribble`, scaled down to a ~5-unit bbox
        // diagonal (< the 8-unit minimum) — too small to be a deliberate erase.
        let full = zigzag(10, 60.0, 3.0, 3.0, 1.0);
        let full_bbox = Rect::from_points(
            &full
                .iter()
                .map(|p| Point::new(p.x, p.y))
                .collect::<Vec<_>>(),
        );
        let full_diagonal =
            (full_bbox.width * full_bbox.width + full_bbox.height * full_bbox.height).sqrt();
        let scale = 5.0 / full_diagonal;
        let points = zigzag(10, 60.0, 3.0, 3.0, scale);
        assert!(!is_scribble(&points));
    }
}
