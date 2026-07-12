use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolType {
    // Legacy documents saved before the Marker tool was removed carry the tool
    // value `"marker"`; alias it to Pen so they deserialize instead of failing.
    #[default]
    #[serde(alias = "marker")]
    Pen,
    Ballpoint,
    FountainPen,
    #[serde(alias = "brush")]
    Pencil,
    Highlighter,
    Eraser,
    Lasso,
    Shape,
    Text,
}

impl ToolType {
    pub fn is_writing_tool(&self) -> bool {
        matches!(
            self,
            ToolType::Pen
                | ToolType::Ballpoint
                | ToolType::FountainPen
                | ToolType::Pencil
                | ToolType::Highlighter
        )
    }

    pub fn is_editing_tool(&self) -> bool {
        matches!(
            self,
            ToolType::Eraser | ToolType::Lasso | ToolType::Shape | ToolType::Text
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The Marker tool was removed, but documents saved with it on disk still
    // carry `"marker"`. Loading one must not crash — it maps to Pen, so the
    // stroke's geometry and style survive (only the obsolete tool label changes).
    #[test]
    fn legacy_marker_tool_deserializes_as_pen() {
        let tool: ToolType =
            serde_json::from_str("\"marker\"").expect("legacy \"marker\" must still deserialize");
        assert_eq!(tool, ToolType::Pen);
    }
}
