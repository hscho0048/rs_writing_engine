use crate::geometry::Point;

use super::viewport::Viewport;

pub fn screen_to_page(screen_x: f32, screen_y: f32, viewport: Viewport) -> Point {
    let viewport = viewport.normalized();
    Point::new(
        (screen_x - viewport.offset_x) / viewport.scale,
        (screen_y - viewport.offset_y) / viewport.scale,
    )
}

pub fn page_to_screen(page_x: f32, page_y: f32, viewport: Viewport) -> Point {
    let viewport = viewport.normalized();
    Point::new(
        page_x * viewport.scale + viewport.offset_x,
        page_y * viewport.scale + viewport.offset_y,
    )
}
