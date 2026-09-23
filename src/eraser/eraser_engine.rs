use crate::geometry::{Point, Rect};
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
    pub fn hit_strokes_along_path<'a>(
        &self,
        page: &'a PageData,
        centers: &[Point],
    ) -> Vec<&'a Stroke> {
        self.hit_indices_along_path(page, centers)
            .into_iter()
            .map(|index| &page.strokes[index])
            .collect()
    }

    /// [`Self::hit_strokes_along_path`] as indices into `page.strokes`, in
    /// z-order — what a caller about to mutate the page needs, so it never has
    /// to look the hits up again by id.
    pub fn hit_indices_along_path(&self, page: &PageData, centers: &[Point]) -> Vec<usize> {
        self.candidate_indices(page, centers)
            .into_iter()
            .filter(|&index| {
                centers
                    .iter()
                    .any(|center| stroke_intersects_circle(&page.strokes[index], *center, self.radius))
            })
            .collect()
    }

    /// The coarse half of the hit test: ascending indices of the strokes the
    /// sweep could touch at all, for a caller that runs its own exact test.
    pub fn candidate_indices(&self, page: &PageData, centers: &[Point]) -> Vec<usize> {
        if centers.is_empty() {
            return Vec::new();
        }
        // Bounding box of the sweep centers, inflated by the eraser radius. Stroke
        // bounding boxes are already width-inflated (Stroke::refresh_metrics), so a
        // stroke that could be hit necessarily overlaps this region — querying the
        // per-page spatial index for it (#7) avoids scanning every stroke. The exact
        // per-center test below then filters the candidates precisely.
        let (mut min_x, mut min_y, mut max_x, mut max_y) =
            (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for center in centers {
            min_x = min_x.min(center.x);
            min_y = min_y.min(center.y);
            max_x = max_x.max(center.x);
            max_y = max_y.max(center.y);
        }
        let region = Rect::new(
            min_x - self.radius,
            min_y - self.radius,
            (max_x - min_x) + self.radius * 2.0,
            (max_y - min_y) + self.radius * 2.0,
        );
        page.stroke_indices_in_region(&region)
    }
}
