use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolType {
    #[default]
    Pen,
    Ballpoint,
    FountainPen,
    Pencil,
    Marker,
    Highlighter,
    Brush,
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
                | ToolType::Marker
                | ToolType::Highlighter
                | ToolType::Brush
        )
    }

    pub fn is_editing_tool(&self) -> bool {
        matches!(
            self,
            ToolType::Eraser | ToolType::Lasso | ToolType::Shape | ToolType::Text
        )
    }
}
