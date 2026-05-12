use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::pdf::pdf_annotation::AnnotationData;
use crate::stroke::stroke::Stroke;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageData {
    pub page_id: String,
    pub width: f32,
    pub height: f32,
    pub rotation: f32,
    pub template_id: Option<String>,
    pub background: Option<String>,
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
