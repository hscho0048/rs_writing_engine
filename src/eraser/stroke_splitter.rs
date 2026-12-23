use crate::geometry::Point;
use crate::stroke::stroke::next_stroke_id;
use crate::stroke::stroke::Stroke;
use crate::stroke::stroke_metrics::polyline_length;
use crate::stroke::stroke_point::StrokePoint;

use super::hit_test::{point_hits_eraser, segment_half_widths, stroke_intersects_circle};

/// `radius` is the eraser's own; the ink's half width is added here.
pub fn split_stroke_at_eraser_contacts(
    stroke: &Stroke,
    centers: &[Point],
    radius: f32,
) -> Option<Vec<Stroke>> {
    if stroke.points.is_empty() {
        return None;
    }
    if centers.is_empty() {
        return None;
    }

    if stroke.text_extent().is_some() {
        // Text is erased whole.
        return centers
            .iter()
            .any(|center| stroke_intersects_circle(stroke, *center, radius))
            .then(Vec::new);
    }

    let half_width = segment_half_widths(stroke);
    if stroke.points.len() == 1 {
        let radius = radius + half_width(0);
        let point = Point::new(stroke.points[0].x, stroke.points[0].y);
        return centers
            .iter()
            .any(|center| point_hits_eraser(point, *center, radius))
            .then(Vec::new);
    }

    let mut segments: Vec<Vec<StrokePoint>> = Vec::new();
    let mut current = Vec::new();
    let mut removed_any = false;

    for (index, pair) in stroke.points.windows(2).enumerate() {
        let radius = radius + half_width(index);
        let start = &pair[0];
        let end = &pair[1];
        let mut cuts = vec![0.0];
        for center in centers {
            cuts.extend(segment_circle_intersections(start, end, *center, radius));
        }
        cuts.push(1.0);
        cuts.sort_by(|a, b| a.total_cmp(b));
        cuts.dedup_by(|a, b| (*a - *b).abs() <= 0.0001);

        for interval in cuts.windows(2) {
            let t0 = interval[0];
            let t1 = interval[1];
            if (t1 - t0).abs() <= f32::EPSILON {
                continue;
            }

            let mid = interpolate_point(start, end, (t0 + t1) * 0.5);
            let hit = centers
                .iter()
                .any(|center| point_hits_eraser(Point::new(mid.x, mid.y), *center, radius));
            if !hit {
                push_segment_point(&mut current, interpolate_point(start, end, t0));
                push_segment_point(&mut current, interpolate_point(start, end, t1));
                continue;
            }

            removed_any = true;
            if !current.is_empty() {
                segments.push(std::mem::take(&mut current));
            }
        }
    }

    if !current.is_empty() {
        segments.push(current);
    }

    if !removed_any {
        return None;
    }

    Some(
        segments
            .into_iter()
            .filter(|points| keeps_visible_segment(points, stroke.style.width, radius))
            .map(|points| replacement_stroke(stroke, points))
            .collect(),
    )
}

fn keeps_visible_segment(points: &[StrokePoint], _stroke_width: f32, _eraser_radius: f32) -> bool {
    // Keep any real (non-degenerate) leftover segment. The previous length
    // threshold discarded legitimate short un-erased pieces, permanently deleting
    // ink the user never touched. Only drop truly degenerate, zero-length runs.
    points.len() >= 2 && polyline_length(points) > 0.01
}

fn replacement_stroke(original: &Stroke, points: Vec<StrokePoint>) -> Stroke {
    let mut stroke = Stroke::new(
        next_stroke_id(),
        original.page_id.clone(),
        original.tool_type.clone(),
        original.style.clone(),
        points,
        original.created_at,
    );
    stroke.updated_at = original.updated_at;
    stroke.text_rotation = original.text_rotation;
    stroke.audio_time_ms = original.audio_time_ms;
    stroke.audio_session_id = original.audio_session_id.clone();
    stroke.owner_id = original.owner_id.clone();
    stroke
}

fn push_segment_point(segment: &mut Vec<StrokePoint>, point: StrokePoint) {
    if segment.last().is_some_and(|last| {
        let dx = last.x - point.x;
        let dy = last.y - point.y;
        dx * dx + dy * dy <= 0.0001
    }) {
        return;
    }
    segment.push(point);
}

fn segment_circle_intersections(
    start: &StrokePoint,
    end: &StrokePoint,
    center: Point,
    radius: f32,
) -> Vec<f32> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let a = dx * dx + dy * dy;
    if a <= f32::EPSILON {
        return Vec::new();
    }

    let fx = start.x - center.x;
    let fy = start.y - center.y;
    let b = 2.0 * (fx * dx + fy * dy);
    let c = fx * fx + fy * fy - radius * radius;
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return Vec::new();
    }

    let sqrt_discriminant = discriminant.sqrt();
    let mut intersections = [
        (-b - sqrt_discriminant) / (2.0 * a),
        (-b + sqrt_discriminant) / (2.0 * a),
    ]
    .into_iter()
    .filter(|t| *t > 0.0 && *t < 1.0)
    .collect::<Vec<_>>();
    intersections.sort_by(|a, b| a.total_cmp(b));
    intersections.dedup_by(|a, b| (*a - *b).abs() <= 0.0001);
    intersections
}

fn interpolate_point(start: &StrokePoint, end: &StrokePoint, t: f32) -> StrokePoint {
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    StrokePoint {
        x: lerp(start.x, end.x),
        y: lerp(start.y, end.y),
        pressure: lerp(start.pressure, end.pressure),
        // Only the difference goes through a float: epoch milliseconds do not
        // fit in an f32, which would round them to 131 s steps.
        timestamp: start.timestamp
            + (end.timestamp.saturating_sub(start.timestamp) as f64 * f64::from(t)).round() as u64,
        speed: lerp(start.speed, end.speed),
        tilt_x: lerp(start.tilt_x, end.tilt_x),
        tilt_y: lerp(start.tilt_y, end.tilt_y),
        azimuth: lerp(start.azimuth, end.azimuth),
        altitude: lerp(start.altitude, end.altitude),
        twist: lerp(start.twist, end.twist),
    }
}
