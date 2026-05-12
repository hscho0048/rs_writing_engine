use crate::geometry::Point;
use crate::storage::page_data::PageData;
use crate::stroke::stroke::Stroke;

use super::hit_test::stroke_intersects_circle;

#[derive(Clone, Debug)]
pub struct EraserEngine {
    pub radius: f32,
}

impl Default for EraserEngine {
    fn default() -> Self {
        Self { radius: 12.0 }
    }
}

impl EraserEngine {
    pub fn hit_stroke_ids(&self, page: &PageData, center: Point) -> Vec<String> {
        page.strokes
            .iter()
            .filter(|stroke| stroke_intersects_circle(stroke, center, self.radius))
            .map(|stroke| stroke.stroke_id.clone())
            .collect()
    }

    pub fn hit_strokes<'a>(&self, page: &'a PageData, center: Point) -> Vec<&'a Stroke> {
        page.strokes
            .iter()
            .filter(|stroke| stroke_intersects_circle(stroke, center, self.radius))
            .collect()
    }

    pub fn hit_strokes_along_path<'a>(
        &self,
        page: &'a PageData,
        centers: &[Point],
    ) -> Vec<&'a Stroke> {
        page.strokes
            .iter()
            .filter(|stroke| {
                centers
                    .iter()
                    .any(|center| stroke_intersects_circle(stroke, *center, self.radius))
            })
            .collect()
    }
}
