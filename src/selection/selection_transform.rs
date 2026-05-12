use crate::geometry::Point;
use crate::stroke::stroke::Stroke;

pub fn translate_stroke(stroke: &mut Stroke, dx: f32, dy: f32) {
    for point in &mut stroke.points {
        point.x += dx;
        point.y += dy;
    }
    stroke.refresh_metrics();
}

pub fn scale_stroke(stroke: &mut Stroke, origin: Point, scale_x: f32, scale_y: f32) {
    for point in &mut stroke.points {
        point.x = origin.x + (point.x - origin.x) * scale_x;
        point.y = origin.y + (point.y - origin.y) * scale_y;
    }

    let width_scale = ((scale_x.abs() + scale_y.abs()) * 0.5).clamp(0.05, 20.0);
    stroke.style.width = (stroke.style.width * width_scale).max(0.1);
    stroke.refresh_metrics();
}
