use crate::geometry::Point;

use super::viewport::Viewport;

pub fn screen_to_page(screen_x: f32, screen_y: f32, viewport: Viewport) -> Point {
    let viewport = viewport.normalized();
    Point::new(
        (screen_x - viewport.offset_x) / viewport.scale,
        (screen_y - viewport.offset_y) / viewport.scale,
    )
}
