use crate::geometry::Point;
use crate::stroke::stroke::next_stroke_id;
use crate::stroke::stroke::Stroke;
use crate::stroke::stroke_point::StrokePoint;

use super::hit_test::point_hits_eraser;

pub fn split_stroke_at_eraser_contact(stroke: &Stroke, center: Point, radius: f32) -> Vec<Stroke> {
    if stroke.points.is_empty() {
        return Vec::new();
    }

    let mut segments: Vec<Vec<StrokePoint>> = Vec::new();
    let mut current = Vec::new();
    let mut removed_any = false;

    for point in &stroke.points {
        let hit = point_hits_eraser(Point::new(point.x, point.y), center, radius);
        if hit {
            removed_any = true;
            if !current.is_empty() {
                segments.push(std::mem::take(&mut current));
            }
        } else {
            current.push(point.clone());
        }
    }

    if !current.is_empty() {
        segments.push(current);
    }

    if !removed_any {
        return Vec::new();
    }

    segments
        .into_iter()
        .filter(|points| !points.is_empty())
        .map(|points| replacement_stroke(stroke, points))
        .collect()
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
    stroke.audio_time_ms = original.audio_time_ms;
    stroke.owner_id = original.owner_id.clone();
    stroke
}
