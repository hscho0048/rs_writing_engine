use crate::geometry::{Point, Rect};
use crate::storage::page_data::PageData;

use super::hit_test::stroke_intersects_circle;

#[derive(Clone, Debug)]
pub struct EraserEngine {
    pub radius: f32,
}

impl EraserEngine {
    /// Indices into `page.strokes` of the strokes the sweep hits, in z-order —
    /// what a caller about to mutate the page needs, so it never has to look the
    /// hits up again by id.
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
        let region = Rect::from_points(centers).inflate(self.radius);
        page.stroke_indices_in_region(&region)
    }
}
