use crate::stroke::stroke::Stroke;

pub fn translate_stroke(stroke: &mut Stroke, dx: f32, dy: f32) {
    for point in &mut stroke.points {
        point.x += dx;
        point.y += dy;
    }
    stroke.refresh_metrics();
}
