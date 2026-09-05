use crate::geometry::{clamp_coordinate, clamp_dimension, Point, MAX_COORDINATE};
use crate::stroke::stroke::Stroke;

pub fn translate_stroke(stroke: &mut Stroke, dx: f32, dy: f32) {
    for point in &mut stroke.points {
        point.x = clamp_coordinate(point.x + dx);
        point.y = clamp_coordinate(point.y + dy);
    }
    stroke.refresh_metrics();
}

/// Callers guard the transform's ARGUMENTS (`WritingEngine::scale_selection`
/// rejects non-finite factors and clamps them to 20x). This clamps its RESULT,
/// which is a different thing: 20x is a legal single gesture, and applying legal
/// gestures repeatedly walks a coordinate to `f32::INFINITY` in 27 steps. Past
/// that point the stroke is not merely huge — it hangs the ink path resampler
/// and explodes the page's spatial grid. Clamping keeps a runaway scale to an
/// absurd-but-finite stroke the user can undo.
pub fn scale_stroke(stroke: &mut Stroke, origin: Point, scale_x: f32, scale_y: f32) {
    for point in &mut stroke.points {
        point.x = clamp_coordinate(origin.x + (point.x - origin.x) * scale_x);
        point.y = clamp_coordinate(origin.y + (point.y - origin.y) * scale_y);
    }

    let width_scale = ((scale_x.abs() + scale_y.abs()) * 0.5).clamp(0.05, 20.0);
    stroke.style.width = clamp_dimension(stroke.style.width * width_scale, MAX_COORDINATE).max(0.1);
    stroke.refresh_metrics();
}
