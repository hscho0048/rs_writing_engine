use serde::{Deserialize, Serialize};

use crate::tool::tool_type::ToolType;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderLayerKind {
    Background,
    PdfAnnotation,
    Highlight,
    Writing,
    Shape,
    Text,
    Selection,
    Preview,
    /// Page images (Workstream F). LAST on purpose: variant indices are the
    /// bincode wire format decoded by render-packet-codec.js.
    Image,
}

impl RenderLayerKind {
    pub fn from_tool(tool_type: &ToolType, is_preview: bool) -> Self {
        if is_preview {
            return Self::Preview;
        }
        match tool_type {
            ToolType::Highlighter => Self::Highlight,
            ToolType::Shape => Self::Shape,
            ToolType::Text => Self::Text,
            _ => Self::Writing,
        }
    }
}
