use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::pdf::pdf_annotation::AnnotationData;
use crate::storage::spatial_index::SpatialIndex;
use crate::stroke::stroke::{next_stroke_id, Stroke};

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
            spatial_index: SpatialIndex::default(),
        }
    }

    pub fn add_stroke(&mut self, stroke: Stroke) {
        self.strokes.push(stroke);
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

    pub fn remove_strokes_by_ids(&mut self, stroke_ids: &[String]) -> Vec<Stroke> {
        let mut removed = Vec::new();
        for stroke_id in stroke_ids {
            if let Some(stroke) = self.remove_stroke(stroke_id) {
                removed.push(stroke);
            }
        }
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

    /// Strokes near `region` via the per-page spatial grid (#7/#8), in z-order.
    /// A coarse superset (cell-level) of the strokes whose bounding box overlaps
    /// `region` — callers still apply their exact geometry test to the result.
    pub fn strokes_in_region(&self, region: &Rect) -> Vec<&Stroke> {
        self.spatial_index
            .candidates(region, &self.strokes)
            .into_iter()
            .map(|index| &self.strokes[index])
            .collect()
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
        for annotation in &mut copy.annotations {
            annotation.page_id = page_id.clone();
        }
        copy.selected_stroke_ids.clear();
        copy.is_deleted = false;
        copy.spatial_index = SpatialIndex::default();
        copy
    }
}
