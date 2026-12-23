use super::stroke_metrics::speed_between;
use super::stroke_point::StrokePoint;

pub fn moving_average(points: &[StrokePoint], window_radius: usize) -> Vec<StrokePoint> {
    if points.len() <= 2 || window_radius == 0 {
        return attach_speed(points.to_vec());
    }

    let mut result = (0..points.len())
        .map(|index| smoothed_point(points, index, window_radius))
        .collect::<Vec<_>>();
    refresh_speed_from(&mut result, 1);
    result
}

pub fn attach_speed(mut points: Vec<StrokePoint>) -> Vec<StrokePoint> {
    refresh_speed_from(&mut points, 1);
    points
}

pub(crate) fn smoothed_point(
    points: &[StrokePoint],
    index: usize,
    window_radius: usize,
) -> StrokePoint {
    if index == 0 || index + 1 == points.len() || window_radius == 0 {
        return points[index].clone();
    }

    let start = index.saturating_sub(window_radius);
    let end = (index + window_radius + 1).min(points.len());
    let slice = &points[start..end];
    let mut smoothed = points[index].clone();
    smoothed.x = slice.iter().map(|p| p.x).sum::<f32>() / slice.len() as f32;
    smoothed.y = slice.iter().map(|p| p.y).sum::<f32>() / slice.len() as f32;
    smoothed.pressure = slice.iter().map(|p| p.pressure).sum::<f32>() / slice.len() as f32;
    // The pen reports tilt in whole degrees, late and in steps.
    smoothed.tilt_x = slice.iter().map(|p| p.tilt_x).sum::<f32>() / slice.len() as f32;
    smoothed.tilt_y = slice.iter().map(|p| p.tilt_y).sum::<f32>() / slice.len() as f32;
    smoothed
}

pub(crate) fn refresh_speed_from(points: &mut [StrokePoint], start_index: usize) {
    for index in start_index.max(1)..points.len() {
        let speed = speed_between(&points[index - 1], &points[index]);
        points[index].speed = speed;
    }
}
