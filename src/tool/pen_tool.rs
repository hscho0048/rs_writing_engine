use crate::stroke::stroke_style::StrokeStyle;

pub fn default_style() -> StrokeStyle {
    StrokeStyle::pen("#000000", 2.0)
}
