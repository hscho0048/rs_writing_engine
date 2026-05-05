use crate::geometry::{Point, Rect};

use super::stroke_point::StrokePoint;

pub fn bounding_box(points: &[StrokePoint]) -> Rect {
    let geometry_points: Vec<Point> = points.iter().map(|p| Point::new(p.x, p.y)).collect();
    Rect::from_points(&geometry_points)
}

pub fn polyline_length(points: &[StrokePoint]) -> f32 {
    points
        .windows(2)
        .map(|pair| {
            let a = Point::new(pair[0].x, pair[0].y);
            let b = Point::new(pair[1].x, pair[1].y);
            a.distance_to(b)
        })
        .sum()
}

pub fn speed_between(previous: &StrokePoint, current: &StrokePoint) -> f32 {
    let distance = Point::new(previous.x, previous.y).distance_to(Point::new(current.x, current.y));
    let elapsed_ms = current.timestamp.saturating_sub(previous.timestamp).max(1) as f32;
    distance / elapsed_ms
}
