use super::stroke_metrics::speed_between;
use super::stroke_point::StrokePoint;

pub fn moving_average(points: &[StrokePoint], window_radius: usize) -> Vec<StrokePoint> {
    if points.len() <= 2 || window_radius == 0 {
        return attach_speed(points.to_vec());
    }

    let mut result = Vec::with_capacity(points.len());

    for index in 0..points.len() {
        if index == 0 || index + 1 == points.len() {
            result.push(points[index].clone());
            continue;
        }

        let start = index.saturating_sub(window_radius);
        let end = (index + window_radius + 1).min(points.len());
        let slice = &points[start..end];

        let mut smoothed = points[index].clone();
        smoothed.x = slice.iter().map(|p| p.x).sum::<f32>() / slice.len() as f32;
        smoothed.y = slice.iter().map(|p| p.y).sum::<f32>() / slice.len() as f32;
        smoothed.pressure = slice.iter().map(|p| p.pressure).sum::<f32>() / slice.len() as f32;
        result.push(smoothed);
    }

    attach_speed(result)
}

pub fn attach_speed(mut points: Vec<StrokePoint>) -> Vec<StrokePoint> {
    for index in 1..points.len() {
        let speed = speed_between(&points[index - 1], &points[index]);
        points[index].speed = speed;
    }
    points
}
