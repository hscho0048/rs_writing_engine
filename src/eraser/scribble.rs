//! Scribble-to-erase detection, run once on a stroke's raw builder points at
//! pen-up. See `docs/superpowers/specs/2026-09-scribble-erase-design.md`.

use std::collections::HashMap;

use crate::eraser::eraser_engine::EraserEngine;
use crate::eraser::hit_test::{sample_eraser_path, stroke_intersects_circle};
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

    // A scribble densifies into thousands of centres, and the plain hit test
    // ran every candidate stroke against all of them. Same result, less work:
    // the two bbox filters go first (they are ANDed with the hit test, so the
    // order is free), and each survivor meets only the centres bucketed near
    // its own bounds. Bucketing drops no centre, so this is exact — unlike
    // keeping one centre per cell, which misses strokes only a dropped centre
    // reached.
    let buckets = CentreBuckets::new(&centers);
    EraserEngine { radius }
        .candidate_indices(page, &centers)
        .into_iter()
        .filter(|&index| {
            let stroke = &page.strokes[index];
            !matches!(stroke.tool_type, ToolType::Text)
                && is_contained(&stroke.bounding_box, &scribble_bbox)
        })
        .filter(|&index| {
            let stroke = &page.strokes[index];
            // Every centre `stroke_intersects_circle` does not bbox-reject lies
            // within `reach` of the stroke's bounds; +1 absorbs f32 rounding.
            let reach = radius + stroke.style.width * 0.5 + 1.0;
            buckets.any_near(&stroke.bounding_box.inflate(reach), |center| {
                stroke_intersects_circle(stroke, center, radius)
            })
        })
        .collect()
}

/// Bucket size for [`CentreBuckets`], in page units: a short stroke's reach
/// spans a few buckets, and a bucket holds a few passes of centres.
const CENTRE_BUCKET: f32 = 32.0;

/// A scribble's centres grouped by `CENTRE_BUCKET`-sized cell, so a stroke
/// is only tested against the centres near it.
struct CentreBuckets<'a> {
    cells: HashMap<(i32, i32), Vec<Point>>,
    all: &'a [Point],
}

impl<'a> CentreBuckets<'a> {
    fn new(centers: &'a [Point]) -> Self {
        let mut cells: HashMap<(i32, i32), Vec<Point>> = HashMap::new();
        for center in centers {
            cells.entry(bucket_of(center.x, center.y)).or_default().push(*center);
        }
        Self {
            cells,
            all: centers,
        }
    }

    /// Whether `hit` holds for any centre inside `rect`'s buckets. A rect
    /// spanning more buckets than there are centres just scans them all.
    fn any_near(&self, rect: &Rect, mut hit: impl FnMut(Point) -> bool) -> bool {
        let (x0, y0) = bucket_of(rect.x, rect.y);
        let (x1, y1) = bucket_of(rect.right(), rect.bottom());
        let span = (i64::from(x1) - i64::from(x0) + 1).saturating_mul(i64::from(y1) - i64::from(y0) + 1);
        if span > self.all.len() as i64 {
            return self.all.iter().any(|center| hit(*center));
        }
        (x0..=x1).any(|cx| {
            (y0..=y1).any(|cy| {
                self.cells
                    .get(&(cx, cy))
                    .is_some_and(|bucket| bucket.iter().any(|center| hit(*center)))
            })
        })
    }
}

/// `as i32` saturates, so a non-finite coordinate lands on an i32 bound (and
/// then on the scan-everything path) rather than wrapping.
fn bucket_of(x: f32, y: f32) -> (i32, i32) {
    ((x / CENTRE_BUCKET).floor() as i32, (y / CENTRE_BUCKET).floor() as i32)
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

    // --- W8: coarse-to-fine targeting must equal the pre-W8 algorithm ---

    use crate::stroke::stroke::Stroke;
    use crate::stroke::stroke_style::StrokeStyle;

    /// The audit's lossy idea, kept only to prove a case it gets wrong: the
    /// first centre in each radius-sized cell, the rest dropped.
    fn cell_representatives(centers: &[Point], cell: f32) -> Vec<Point> {
        let mut seen = std::collections::HashSet::new();
        centers
            .iter()
            .copied()
            .filter(|c| seen.insert(((c.x / cell).floor() as i32, (c.y / cell).floor() as i32)))
            .collect()
    }

    fn centres_of(points: &[StrokePoint], radius: f32) -> Vec<Point> {
        points
            .windows(2)
            .flat_map(|p| sample_eraser_path(Point::new(p[0].x, p[0].y), Point::new(p[1].x, p[1].y), radius))
            .collect()
    }

    /// The pre-W8 `scribble_targets`, verbatim in effect: every centre, the
    /// text and containment filters applied after the hit test.
    fn reference_targets(page: &PageData, points: &[StrokePoint], width: f32) -> Vec<usize> {
        let radius = width / 2.0 + 2.0;
        let bbox = Rect::from_points(&points.iter().map(|p| Point::new(p.x, p.y)).collect::<Vec<_>>());
        EraserEngine { radius }
            .hit_indices_along_path(page, &centres_of(points, radius))
            .into_iter()
            .filter(|&i| !matches!(page.strokes[i].tool_type, ToolType::Text))
            .filter(|&i| is_contained(&page.strokes[i].bounding_box, &bbox))
            .collect()
    }

    /// What the audit's lossy suggestion would have done: one centre per
    /// radius cell, tested at the plain radius.
    fn lossy_grid_targets(page: &PageData, points: &[StrokePoint], width: f32) -> Vec<usize> {
        let radius = width / 2.0 + 2.0;
        let bbox = Rect::from_points(&points.iter().map(|p| Point::new(p.x, p.y)).collect::<Vec<_>>());
        EraserEngine { radius }
            .hit_indices_along_path(page, &cell_representatives(&centres_of(points, radius), radius))
            .into_iter()
            .filter(|&i| is_contained(&page.strokes[i].bounding_box, &bbox))
            .collect()
    }

    fn stroke(id: String, tool: ToolType, width: f32, points: Vec<StrokePoint>) -> Stroke {
        Stroke::new(id, "p".into(), tool, StrokeStyle::pen("#000000", width), points, 1)
    }

    #[test]
    fn coarse_to_fine_matches_the_reference_on_a_dense_page() {
        let mut page = PageData::new("p", 400.0, 400.0);
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        for i in 0..900 {
            let (x, y) = ((i % 30) as f32 * 10.0 + next() * 6.0, (i / 30) as f32 * 10.0 + next() * 6.0);
            let (dx, dy, width) = (next() * 8.0 - 4.0, next() * 8.0 - 4.0, 0.5 + next() * 4.0);
            let tool = if i % 17 == 0 { ToolType::Text } else { ToolType::Pen };
            page.add_stroke(stroke(
                format!("s{i}"),
                tool,
                width,
                vec![StrokePoint::new(x, y, 1), StrokePoint::new(x + dx, y + dy, 2)],
            ));
        }
        for (legs, leg_width, drift, width, scale) in [
            (18, 60.0, 6.0, 4.0, 1.0),
            (30, 120.0, 4.0, 1.0, 2.0),
            (12, 40.0, 9.0, 12.0, 1.5),
        ] {
            let scribble = zigzag(legs, leg_width, drift, 2.0, scale);
            let expected = reference_targets(&page, &scribble, width);
            assert!(!expected.is_empty(), "the case must erase something");
            assert_eq!(scribble_targets(&page, &scribble, width), expected);
        }
    }

    #[test]
    fn a_stroke_touched_only_by_a_non_representative_centre_is_still_erased() {
        let width = 4.0;
        let radius = width / 2.0 + 2.0;
        let scribble = zigzag(10, 40.0, 8.0, 1.0, 1.0);
        let bbox = Rect::from_points(&scribble.iter().map(|p| Point::new(p.x, p.y)).collect::<Vec<_>>());
        let centres = centres_of(&scribble, radius);
        let representatives = cell_representatives(&centres, radius);
        // A 1-wide dash (eraser reach radius + 0.5) just inside the reach of some
        // centre, pushed away from every representative's reach.
        let reach = radius + 0.5;
        let spot = centres
            .iter()
            .flat_map(|c| {
                (0..16).map(move |k| {
                    let a = k as f32 * std::f32::consts::TAU / 16.0;
                    Point::new(c.x + a.cos() * (reach - 0.2), c.y + a.sin() * (reach - 0.2))
                })
            })
            .find(|p| {
                bbox.contains_point(*p)
                    && representatives.iter().all(|r| p.distance_to(*r) > reach + 0.2)
            })
            .expect("a spot only a dropped centre reaches");
        let mut page = PageData::new("p", 200.0, 200.0);
        page.add_stroke(stroke(
            "dash".into(),
            ToolType::Pen,
            1.0,
            vec![StrokePoint::new(spot.x, spot.y, 1), StrokePoint::new(spot.x + 0.01, spot.y, 2)],
        ));

        assert_eq!(reference_targets(&page, &scribble, width), vec![0]);
        assert!(lossy_grid_targets(&page, &scribble, width).is_empty(), "a lossy dedupe misses it");
        assert_eq!(scribble_targets(&page, &scribble, width), vec![0]);
    }
}
