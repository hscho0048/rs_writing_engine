use std::cell::RefCell;
use std::collections::HashMap;

use crate::geometry::Rect;
use crate::stroke::stroke::Stroke;

// Grid cell size in page units. Pages are ~720-1080 wide, strokes span a handful
// of cells; 256 keeps the grid small while still pruning most strokes per query.
const CELL_SIZE: f32 = 256.0;

/// Most cells one rectangle may be expanded into, whether that is a stroke being
/// indexed or a region being queried.
///
/// 1024 cells is a 32x32 block — roughly 8000x8000 page units, or a stroke
/// spanning dozens of pages, so nothing a person draws comes close. The cap is
/// not about typical cost, it is about the worst case being finite: cell counts
/// grow with the AREA of a bounding box, so a selection dragged to the scale
/// clamp four times running (a legal gesture, all coordinates finite) reaches
/// ~1e7 cells and the next eraser tap never returns. Rectangles past the cap are
/// not gridded at all — they fall back to being scanned linearly, which is
/// correct because `candidates` only promises a superset.
const MAX_CELLS_PER_RECT: i64 = 1024;

fn cell_bounds(rect: &Rect) -> (i32, i32, i32, i32) {
    // `as i32` saturates, so a non-finite or astronomically large edge lands on
    // an i32 bound rather than wrapping; `cell_span` then rejects the range.
    let to_cell = |value: f32| (value / CELL_SIZE).floor() as i32;
    (
        to_cell(rect.x),
        to_cell(rect.y),
        to_cell(rect.x + rect.width),
        to_cell(rect.y + rect.height),
    )
}

/// Cell count of a `cell_bounds` range, or `None` when it exceeds
/// [`MAX_CELLS_PER_RECT`]. Computed in `i64` because the i32 range spans more
/// cells than an i32 can count.
fn cell_span(x0: i32, y0: i32, x1: i32, y1: i32) -> Option<i64> {
    let columns = i64::from(x1) - i64::from(x0) + 1;
    let rows = i64::from(y1) - i64::from(y0) + 1;
    if columns <= 0 || rows <= 0 {
        return Some(0);
    }
    let cells = columns.saturating_mul(rows);
    (cells <= MAX_CELLS_PER_RECT).then_some(cells)
}

/// Grid cell coordinate → indices of strokes whose bounding box overlaps that cell.
#[derive(Default)]
struct Grid {
    cells: HashMap<(i32, i32), Vec<usize>>,
    /// Strokes too large to grid (see [`MAX_CELLS_PER_RECT`]). Returned by every
    /// query, so the caller's exact geometry test still sees them.
    oversized: Vec<usize>,
}

fn build(strokes: &[Stroke]) -> Grid {
    let mut grid = Grid::default();
    for (index, stroke) in strokes.iter().enumerate() {
        insert(&mut grid, index, stroke);
    }
    grid
}

fn insert(grid: &mut Grid, index: usize, stroke: &Stroke) {
    let (x0, y0, x1, y1) = cell_bounds(&stroke.hit_bounds());
    if cell_span(x0, y0, x1, y1).is_none() {
        grid.oversized.push(index);
        return;
    }
    for cx in x0..=x1 {
        for cy in y0..=y1 {
            grid.cells.entry((cx, cy)).or_default().push(index);
        }
    }
}

/// Per-page uniform grid over stroke bounding boxes (#7/#8). Lets the eraser and
/// lasso gather only the strokes near a query region instead of scanning every
/// stroke and running the precise geometry test on all of them. Built lazily from
/// the page's strokes and dropped (invalidated) whenever the stroke set changes
/// in a way that moves indices, so the cached indices always match the current
/// `strokes` slice; an append (a commit) is indexed in place instead. Derived data:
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
        // A query region too large to walk cell by cell answers with every
        // stroke: a linear scan is the fallback, and still a superset.
        if cell_span(x0, y0, x1, y1).is_none() {
            return (0..strokes.len()).collect();
        }
        let mut indices = grid.oversized.clone();
        for cx in x0..=x1 {
            for cy in y0..=y1 {
                if let Some(cell) = grid.cells.get(&(cx, cy)) {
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

    /// Index a stroke just appended at `index` (the new last one — no existing
    /// index moves, so the grid stays valid). A grid not built yet stays
    /// unbuilt; the next query builds it with this stroke included.
    pub fn push(&self, index: usize, stroke: &Stroke) {
        if let Some(grid) = self.0.borrow_mut().as_mut() {
            insert(grid, index, stroke);
        }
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

    // W8: appending onto a built grid (a commit) answers every query exactly as
    // a full rebuild would — gridded and oversized strokes alike — and keeps the
    // grid built instead of dropping it.
    #[test]
    fn pushing_onto_a_built_grid_matches_a_full_rebuild() {
        let index = SpatialIndex::default();
        let mut strokes: Vec<Stroke> = (0..40)
            .map(|i| stroke_at(&format!("s{i}"), i as f32 * 37.0, i as f32 * 23.0))
            .collect();
        let everything = Rect::new(-100.0, -100.0, 3000.0, 3000.0);
        index.candidates(&everything, &strokes);

        strokes.push(stroke_at("new", 700.0, 300.0));
        index.push(strokes.len() - 1, &strokes[strokes.len() - 1]);
        let mut huge = stroke_at("huge", 0.0, 0.0);
        huge.bounding_box = Rect::new(-5.0e6, -5.0e6, 1.0e7, 1.0e7);
        strokes.push(huge);
        index.push(strokes.len() - 1, &strokes[strokes.len() - 1]);

        assert!(index.0.borrow().is_some(), "the grid stays built");
        for probe in [
            Rect::new(690.0, 290.0, 30.0, 30.0),
            Rect::new(0.0, 0.0, 60.0, 60.0),
            Rect::new(900_000.0, 900_000.0, 10.0, 10.0),
            everything,
        ] {
            assert_eq!(
                index.candidates(&probe, &strokes),
                SpatialIndex::default().candidates(&probe, &strokes),
                "probe {probe:?}"
            );
        }
    }

    // An unbuilt grid stays unbuilt on push: the next query builds it whole.
    #[test]
    fn pushing_onto_an_unbuilt_grid_leaves_it_to_the_next_query() {
        let index = SpatialIndex::default();
        let strokes = vec![stroke_at("a", 10.0, 10.0)];
        index.push(0, &strokes[0]);
        assert!(index.0.borrow().is_none());
        assert_eq!(index.candidates(&Rect::new(0.0, 0.0, 50.0, 50.0), &strokes), vec![0]);
    }

    // Cell counts grow with the AREA of a bounding box, so a stroke scaled to a
    // few hundred thousand units across is millions of cells and the build never
    // returns. It must be answered by a linear fallback instead — and still be
    // found, because `candidates` promises a superset.
    #[test]
    fn an_oversized_stroke_falls_back_to_a_linear_scan() {
        let index = SpatialIndex::default();
        let mut huge = stroke_at("huge", 0.0, 0.0);
        huge.bounding_box = Rect::new(-5.0e6, -5.0e6, 1.0e7, 1.0e7);
        let strokes = vec![stroke_at("normal", 10.0, 10.0), huge];

        let near_origin = index.candidates(&Rect::new(0.0, 0.0, 50.0, 50.0), &strokes);
        assert_eq!(near_origin, vec![0, 1], "the oversized stroke stays a candidate");
        // Far from every gridded stroke, the oversized one is still offered.
        assert_eq!(
            index.candidates(&Rect::new(900_000.0, 900_000.0, 10.0, 10.0), &strokes),
            vec![1]
        );
    }

    // The same cap on the query side: an eraser sweep whose region is enormous
    // (or non-finite, which saturates to the i32 bounds) must not be walked cell
    // by cell either.
    #[test]
    fn an_oversized_query_region_falls_back_to_a_linear_scan() {
        let index = SpatialIndex::default();
        let strokes = vec![stroke_at("a", 10.0, 10.0), stroke_at("b", 900.0, 900.0)];

        assert_eq!(
            index.candidates(&Rect::new(-5.0e6, -5.0e6, 1.0e7, 1.0e7), &strokes),
            vec![0, 1]
        );
        assert_eq!(
            index.candidates(&Rect::new(f32::NEG_INFINITY, 0.0, f32::INFINITY, 10.0), &strokes),
            vec![0, 1]
        );
    }
}
