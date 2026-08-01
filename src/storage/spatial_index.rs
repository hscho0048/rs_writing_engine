use std::cell::RefCell;
use std::collections::HashMap;

use crate::geometry::Rect;
use crate::stroke::stroke::Stroke;

// Grid cell size in page units. Pages are ~720-1080 wide, strokes span a handful
// of cells; 256 keeps the grid small while still pruning most strokes per query.
const CELL_SIZE: f32 = 256.0;

fn cell_bounds(rect: &Rect) -> (i32, i32, i32, i32) {
    let to_cell = |value: f32| (value / CELL_SIZE).floor() as i32;
    (
        to_cell(rect.x),
        to_cell(rect.y),
        to_cell(rect.x + rect.width),
        to_cell(rect.y + rect.height),
    )
}

/// Grid cell coordinate → indices of strokes whose bounding box overlaps that cell.
type Grid = HashMap<(i32, i32), Vec<usize>>;

fn build(strokes: &[Stroke]) -> Grid {
    let mut grid: Grid = HashMap::new();
    for (index, stroke) in strokes.iter().enumerate() {
        let (x0, y0, x1, y1) = cell_bounds(&stroke.bounding_box);
        for cx in x0..=x1 {
            for cy in y0..=y1 {
                grid.entry((cx, cy)).or_default().push(index);
            }
        }
    }
    grid
}

/// Per-page uniform grid over stroke bounding boxes (#7/#8). Lets the eraser and
/// lasso gather only the strokes near a query region instead of scanning every
/// stroke and running the precise geometry test on all of them. Built lazily from
/// the page's strokes and dropped (invalidated) whenever the stroke set changes,
/// so the cached indices always match the current `strokes` slice. Derived data:
/// never serialized, ignored in equality (the field on `PageData` is `serde(skip)`).
#[derive(Default)]
pub struct SpatialIndex(RefCell<Option<Grid>>);

impl SpatialIndex {
    /// Indices (into `strokes`, in ascending order) of strokes whose grid cells
    /// overlap `region`. Rebuilds the grid from `strokes` if it was invalidated.
    pub fn candidates(&self, region: &Rect, strokes: &[Stroke]) -> Vec<usize> {
        let mut slot = self.0.borrow_mut();
        let grid = slot.get_or_insert_with(|| build(strokes));
        let (x0, y0, x1, y1) = cell_bounds(region);
        let mut indices = Vec::new();
        for cx in x0..=x1 {
            for cy in y0..=y1 {
                if let Some(cell) = grid.get(&(cx, cy)) {
                    indices.extend_from_slice(cell);
                }
            }
        }
        // A stroke spanning several cells appears once per cell; keep it once and
        // in stroke order so callers preserve z-order.
        indices.sort_unstable();
        indices.dedup();
        indices
    }

    /// Drop the cached grid; the next query rebuilds it from the current strokes.
    pub fn invalidate(&self) {
        self.0.borrow_mut().take();
    }
}

// Clone starts empty (rebuilt on demand) rather than copying derived data.
impl Clone for SpatialIndex {
    fn clone(&self) -> Self {
        Self::default()
    }
}

// Derived from the page's strokes, so two pages that differ only in index state
// are still equal.
impl PartialEq for SpatialIndex {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for SpatialIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SpatialIndex")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::stroke::stroke_style::StrokeStyle;
    use crate::tool::tool_type::ToolType;

    fn stroke_at(id: &str, x: f32, y: f32) -> Stroke {
        Stroke::new(
            id.to_string(),
            "p".to_string(),
            ToolType::Pen,
            StrokeStyle::pen("#000000", 2.0),
            vec![StrokePoint::new(x, y, 1), StrokePoint::new(x + 5.0, y + 5.0, 2)],
            1,
        )
    }

    // #7/#8: the grid prunes far strokes, and invalidation keeps cached indices
    // valid against the current stroke slice after the set changes.
    #[test]
    fn prunes_far_strokes_and_rebuilds_after_change() {
        let index = SpatialIndex::default();
        let mut strokes = vec![stroke_at("a", 10.0, 10.0), stroke_at("b", 900.0, 900.0)];

        assert_eq!(index.candidates(&Rect::new(0.0, 0.0, 50.0, 50.0), &strokes), vec![0]);
        assert!(index
            .candidates(&Rect::new(2000.0, 2000.0, 10.0, 10.0), &strokes)
            .is_empty());

        // Stroke set changed: without invalidation the cached indices would point
        // past the shortened slice.
        strokes.remove(0);
        index.invalidate();
        assert_eq!(index.candidates(&Rect::new(880.0, 880.0, 60.0, 60.0), &strokes), vec![0]);
    }
}
