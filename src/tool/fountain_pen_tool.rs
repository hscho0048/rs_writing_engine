use crate::stroke::stroke_style::StrokeStyle;

pub fn default_style() -> StrokeStyle {
    let mut style = StrokeStyle::pen("#111111", 5.0);
    style.pressure_enabled = true;
    style.tilt_enabled = true;
    style.smoothing_level = 0.20;
    style
}
