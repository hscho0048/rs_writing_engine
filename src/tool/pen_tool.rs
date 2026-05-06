use crate::stroke::stroke_style::StrokeStyle;

pub fn default_style() -> StrokeStyle {
    let mut style = StrokeStyle::pen("#000000", 2.0);
    style.smoothing_level = 0.30;
    style
}
