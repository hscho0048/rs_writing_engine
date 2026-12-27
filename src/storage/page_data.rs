use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::pdf::pdf_annotation::AnnotationData;
use crate::storage::spatial_index::SpatialIndex;
use crate::stroke::stroke::{next_stroke_id, Stroke};
use crate::tool::tool_type::ToolType;

/// A placed raster image (Workstream F). Page coordinates; the pixels live in
/// the host's asset store under `asset_id`. Always drawn below all ink.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageItem {
    pub image_id: String,
    pub asset_id: String,
    pub mime: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub rotation: f32,
}

impl ImageItem {
    pub fn bounds(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageData {
    pub page_id: String,
    pub width: f32,
    pub height: f32,
    // Source-page display rotation in degrees (0/90/180/270), stored per page so an
    // imported PDF with rotated pages keeps ink aligned on export. serde default keeps
    // documents saved before per-page rotation loading unchanged (they read as 0).
    #[serde(default)]
    pub rotation: f32,
    pub template_id: Option<String>,
    pub background: Option<String>,
    // Opaque template customization (background color, stroke width, center
    // guide line). serde default keeps pre-existing pages loading unchanged.
    #[serde(default)]
    pub template_options: Option<serde_json::Value>,
    #[serde(default)]
    pub pdf_text: Option<String>,
    pub strokes: Vec<Stroke>,
    pub annotations: Vec<AnnotationData>,
    pub selected_stroke_ids: Vec<String>,
    pub is_deleted: bool,
    /// Placed images, in insertion (z) order. Skipped when empty so documents
    /// without images serialize byte-identically to before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<ImageItem>,
    /// Per-page spatial grid over stroke bounding boxes (#7/#8). Derived data:
    /// never serialized, ignored in equality, rebuilt lazily after edits.
    #[serde(skip)]
    spatial_index: SpatialIndex,
}

impl PageData {
    pub fn new(page_id: impl Into<String>, width: f32, height: f32) -> Self {
        Self {
            page_id: page_id.into(),
            width,
            height,
            rotation: 0.0,
            template_id: None,
            background: None,
            template_options: None,
            pdf_text: None,
            strokes: Vec::new(),
            annotations: Vec::new(),
            selected_stroke_ids: Vec::new(),
            is_deleted: false,
            images: Vec::new(),
            spatial_index: SpatialIndex::default(),
        }
    }

    /// Removes the images with these ids; returns them with their original
    /// indices (ascending) so undo can restore z-order.
    pub fn remove_images_by_ids(&mut self, image_ids: &[String]) -> (Vec<ImageItem>, Vec<usize>) {
        let mut removed = Vec::new();
        let mut indices = Vec::new();
        let mut index = 0;
        self.images.retain(|image| {
            let keep = !image_ids.contains(&image.image_id);
            if !keep {
                removed.push(image.clone());
                indices.push(index);
            }
            index += 1;
            keep
        });
        (removed, indices)
    }

    /// Appends a stroke. No existing index moves, so the spatial grid (if
    /// built) just gains the new stroke's cells instead of being dropped.
    pub fn add_stroke(&mut self, stroke: Stroke) {
        self.strokes.push(stroke);
        let index = self.strokes.len() - 1;
        self.spatial_index.push(index, &self.strokes[index]);
    }

    /// For callers that edit strokes in place through the public `strokes` Vec
    /// (a selection move/scale): bounding boxes changed under the spatial grid,
    /// so it must be rebuilt before the next hit query.
    pub fn invalidate_spatial_index(&self) {
        self.spatial_index.invalidate();
    }

    /// Inserts a stroke at `index`, clamped to the current length. Used by undo to
    /// restore a removed stroke at its original z-order position instead of the top.
    pub fn insert_stroke_at(&mut self, index: usize, stroke: Stroke) {
        let index = index.min(self.strokes.len());
        self.strokes.insert(index, stroke);
        self.spatial_index.invalidate();
    }

    pub fn remove_stroke(&mut self, stroke_id: &str) -> Option<Stroke> {
        let index = self
            .strokes
            .iter()
            .position(|stroke| stroke.stroke_id == stroke_id)?;
        self.spatial_index.invalidate();
        Some(self.strokes.remove(index))
    }

    /// Removes the named strokes in one pass (one index invalidate) and returns
    /// them in z-order. Ids not on the page are ignored. Off the pointer hot
    /// path (undo, selection delete); the erasers remove by index instead.
    pub fn remove_strokes_by_ids(&mut self, stroke_ids: &[String]) -> Vec<Stroke> {
        let named: HashSet<&str> = stroke_ids.iter().map(String::as_str).collect();
        let indices: Vec<usize> = self
            .strokes
            .iter()
            .enumerate()
            .filter(|(_, stroke)| named.contains(stroke.stroke_id.as_str()))
            .map(|(index, _)| index)
            .collect();
        self.remove_strokes_at(&indices)
    }

    /// Removes the strokes at `indices` (strictly ascending, e.g. a hit query's
    /// result) in one pass with one index invalidate; returns them in z-order.
    pub fn remove_strokes_at(&mut self, indices: &[usize]) -> Vec<Stroke> {
        if indices.is_empty() {
            return Vec::new();
        }
        let mut position = 0;
        let mut pending = indices.iter().peekable();
        let removed = self
            .strokes
            .extract_if(.., |_| {
                let hit = pending.next_if_eq(&&position).is_some();
                position += 1;
                hit
            })
            .collect();
        self.spatial_index.invalidate();
        removed
    }

    pub fn replace_stroke(&mut self, stroke_id: &str, replacements: Vec<Stroke>) -> Option<Stroke> {
        let index = self
            .strokes
            .iter()
            .position(|stroke| stroke.stroke_id == stroke_id)?;
        let original = self.strokes.remove(index);
        for (offset, replacement) in replacements.into_iter().enumerate() {
            self.strokes.insert(index + offset, replacement);
        }
        self.spatial_index.invalidate();
        Some(original)
    }

    /// `replace_stroke` for a batch addressed by index (strictly ascending, as
    /// a hit query returns them): each stroke's pieces take its slot, so z-order
    /// is kept, and the spatial index is invalidated once. Returns the indices
    /// the pieces landed at, ascending. No id lookups — hashing every stroke id
    /// per eraser move cost more than the scans it replaced.
    // ponytail: one splice per replaced stroke (a tail memmove each); rebuild
    // the Vec in one pass if a single move ever splits hundreds of strokes.
    pub fn replace_strokes_at(&mut self, replacements: Vec<(usize, Vec<Stroke>)>) -> Vec<usize> {
        let mut piece_indices = Vec::new();
        // Where each stroke's pieces start once every earlier replacement has
        // grown (or, erased whole, shrunk) the list ahead of it.
        let mut shift = 0isize;
        for (index, pieces) in &replacements {
            let start = (*index as isize + shift) as usize;
            piece_indices.extend(start..start + pieces.len());
            shift += pieces.len() as isize - 1;
        }
        for (index, pieces) in replacements.into_iter().rev() {
            self.strokes.splice(index..=index, pieces);
        }
        self.spatial_index.invalidate();
        piece_indices
    }

    /// Strokes near `region` via the per-page spatial grid (#7/#8), in z-order.
    /// A coarse superset (cell-level) of the strokes whose bounding box overlaps
    /// `region` — callers still apply their exact geometry test to the result.
    pub fn strokes_in_region(&self, region: &Rect) -> Vec<&Stroke> {
        self.stroke_indices_in_region(region)
            .into_iter()
            .map(|index| &self.strokes[index])
            .collect()
    }

    /// [`Self::strokes_in_region`] as ascending indices into `strokes`.
    pub fn stroke_indices_in_region(&self, region: &Rect) -> Vec<usize> {
        self.spatial_index.candidates(region, &self.strokes)
    }

    /// Deep copy under a new identity, for page duplication. Strokes and
    /// annotations are re-stamped with the new page id and strokes get fresh ids
    /// (stroke ids are document-unique: search entries and audio links key on
    /// them). Selection is dropped and the spatial index rebuilds lazily.
    // ponytail: annotation ids are kept as-is — annotations are per-page and
    // nothing indexes them document-wide yet.
    pub fn cloned_as(&self, page_id: impl Into<String>) -> Self {
        let page_id = page_id.into();
        let mut copy = self.clone();
        copy.page_id = page_id.clone();
        for stroke in &mut copy.strokes {
            stroke.page_id = page_id.clone();
            stroke.stroke_id = next_stroke_id();
        }
        for image in &mut copy.images {
            // ponytail: reuses the stroke sequence, so the new id is
            // document-unique and keeps the `image_` prefix.
            image.image_id = format!("image_{}", next_stroke_id());
        }
        for annotation in &mut copy.annotations {
            annotation.page_id = page_id.clone();
        }
        copy.selected_stroke_ids.clear();
        copy.is_deleted = false;
        copy.spatial_index = SpatialIndex::default();
        copy
    }

    /// Rotate the page 90° clockwise in place: size swaps, `rotation` advances,
    /// and every stroke point / annotation rect maps (x, y) → (H − y, x) with H
    /// the pre-rotation height, so ink stays glued to what it was written over.
    /// A text anchor's points carry only its position, so the glyphs need their
    /// own quarter turn (`Stroke::text_rotation`) on top of the point remap —
    /// without it typed text stays upright while handwriting turns 90°. The
    /// fountain pen's nib angle takes the same turn, or its lines change width.
    pub fn rotate_clockwise(&mut self) {
        let old_height = self.height;
        for stroke in &mut self.strokes {
            for point in &mut stroke.points {
                let (x, y) = (point.x, point.y);
                point.x = old_height - y;
                point.y = x;
                // The pencil's softer edge lies on the side the pen leaned to.
                if matches!(stroke.tool_type, ToolType::Pencil) {
                    (point.tilt_x, point.tilt_y) = (-point.tilt_y, point.tilt_x);
                }
            }
            // The fountain pen's nib keeps the angle it was written at.
            if matches!(stroke.tool_type, ToolType::Text | ToolType::FountainPen) {
                stroke.text_rotation = (stroke.text_rotation + 90.0).rem_euclid(360.0);
            }
            stroke.refresh_metrics();
        }
        for annotation in &mut self.annotations {
            let rect = annotation.target_rect;
            annotation.target_rect = Rect::new(
                old_height - (rect.y + rect.height),
                rect.x,
                rect.height,
                rect.width,
            );
        }
        for image in &mut self.images {
            let (x, y, width, height) = (image.x, image.y, image.width, image.height);
            image.x = old_height - (y + height);
            image.y = x;
            image.width = height;
            image.height = width;
            image.rotation = (image.rotation + 90.0).rem_euclid(360.0);
        }
        std::mem::swap(&mut self.width, &mut self.height);
        self.rotation = (self.rotation + 90.0).rem_euclid(360.0);
        self.spatial_index.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::stroke::stroke_style::StrokeStyle;

    fn stroke_with_id(id: &str) -> Stroke {
        Stroke::new(
            id.to_string(),
            "p".to_string(),
            ToolType::Pen,
            StrokeStyle::pen("#111111", 2.0),
            vec![StrokePoint::new(0.0, 0.0, 1), StrokePoint::new(10.0, 0.0, 2)],
            1,
        )
    }

    fn ids(page: &PageData) -> Vec<&str> {
        page.strokes.iter().map(|stroke| stroke.stroke_id.as_str()).collect()
    }

    #[test]
    fn replace_strokes_at_swaps_each_original_for_its_pieces_in_place() {
        let mut page = PageData::new("p", 100.0, 100.0);
        for id in ["a", "b", "c", "d", "e"] {
            page.add_stroke(stroke_with_id(id));
        }
        let landed = page.replace_strokes_at(vec![
            (0, vec![stroke_with_id("a1"), stroke_with_id("a2")]),
            (2, vec![]),
            (3, vec![stroke_with_id("d1")]),
            (4, vec![stroke_with_id("e1"), stroke_with_id("e2"), stroke_with_id("e3")]),
        ]);
        assert_eq!(ids(&page), ["a1", "a2", "b", "d1", "e1", "e2", "e3"]);
        let pieces: Vec<&str> = landed.iter().map(|&i| page.strokes[i].stroke_id.as_str()).collect();
        assert_eq!(pieces, ["a1", "a2", "d1", "e1", "e2", "e3"]);
    }

    #[test]
    fn remove_strokes_at_takes_the_indexed_strokes_out_in_z_order() {
        let mut page = PageData::new("p", 100.0, 100.0);
        for id in ["a", "b", "c", "d"] {
            page.add_stroke(stroke_with_id(id));
        }
        let removed = page.remove_strokes_at(&[1, 3]);
        assert_eq!(removed.iter().map(|s| s.stroke_id.as_str()).collect::<Vec<_>>(), ["b", "d"]);
        assert_eq!(ids(&page), ["a", "c"]);
    }

    #[test]
    fn remove_strokes_by_ids_removes_every_named_stroke_small_or_large_batch() {
        for count in [3usize, 40] {
            let mut page = PageData::new("p", 100.0, 100.0);
            let all: Vec<String> = (0..count * 2).map(|i| format!("s{i}")).collect();
            for id in &all {
                page.add_stroke(stroke_with_id(id));
            }
            let gone: Vec<String> = all.iter().step_by(2).rev().cloned().collect();
            let removed = page.remove_strokes_by_ids(&gone);
            assert_eq!(removed.len(), count);
            assert!(page.strokes.iter().all(|s| !gone.contains(&s.stroke_id)));
            assert_eq!(page.strokes.len(), count);
        }
    }
}
