use super::stroke_point::StrokePoint;

pub fn predict_next_points(points: &[StrokePoint], count: usize) -> Vec<StrokePoint> {
    if points.len() < 2 || count == 0 {
        return Vec::new();
    }

    let last = points.last().expect("points len checked");
    let previous = &points[points.len() - 2];
    let dx = last.x - previous.x;
    let dy = last.y - previous.y;
    let dt = last.timestamp.saturating_sub(previous.timestamp).max(1);

    (1..=count)
        .map(|step| {
            let mut predicted = last.clone();
            predicted.x += dx * step as f32;
            predicted.y += dy * step as f32;
            predicted.timestamp += dt * step as u64;
            predicted
        })
        .collect()
}
