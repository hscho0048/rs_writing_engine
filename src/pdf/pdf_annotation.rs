use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::stroke::stroke_style::StrokeStyle;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationType {
    Ink,
    Highlight,
    Underline,
    Strikethrough,
    Squiggly,
    FreeText,
    StickyNote,
    Shape,
    Arrow,
    Stamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnnotationData {
    pub annotation_id: String,
    pub page_id: String,
    pub annotation_type: AnnotationType,
    pub target_rect: Rect,
    pub content: Option<String>,
    pub style: StrokeStyle,
    pub created_at: u64,
    pub updated_at: u64,
}
