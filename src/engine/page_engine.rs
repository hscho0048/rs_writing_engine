use crate::geometry::Point;
use crate::storage::page_data::PageData;
use crate::stroke::stroke::Stroke;

pub struct PageEngine;

impl PageEngine {
    pub fn add_stroke(page: &mut PageData, stroke: Stroke) {
        page.add_stroke(stroke);
    }

    pub fn strokes_near_point(page: &PageData, point: Point, radius: f32) -> Vec<String> {
        let hit_rect = crate::geometry::Rect::new(
            point.x - radius,
            point.y - radius,
            radius * 2.0,
            radius * 2.0,
        );
        page.strokes
            .iter()
            .filter(|stroke| stroke.bounding_box.intersects(&hit_rect))
            .map(|stroke| stroke.stroke_id.clone())
            .collect()
    }
}
