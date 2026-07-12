use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::pdf::pdf_annotation::AnnotationData;
use crate::stroke::stroke::Stroke;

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
        }
    }

    pub fn add_stroke(&mut self, stroke: Stroke) {
        self.strokes.push(stroke);
    }

    /// Inserts a stroke at `index`, clamped to the current length. Used by undo to
    /// restore a removed stroke at its original z-order position instead of the top.
    pub fn insert_stroke_at(&mut self, index: usize, stroke: Stroke) {
        let index = index.min(self.strokes.len());
        self.strokes.insert(index, stroke);
    }

    pub fn remove_stroke(&mut self, stroke_id: &str) -> Option<Stroke> {
        let index = self
            .strokes
            .iter()
            .position(|stroke| stroke.stroke_id == stroke_id)?;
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
        Some(original)
    }

    pub fn strokes_intersecting_rect(&self, rect: &Rect) -> Vec<&Stroke> {
        self.strokes
            .iter()
            .filter(|stroke| stroke.bounding_box.intersects(rect))
            .collect()
    }
}
