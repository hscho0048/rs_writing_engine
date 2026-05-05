use crate::stroke::stroke_style::StrokeStyle;

pub fn default_style() -> StrokeStyle {
    StrokeStyle {
        pressure_enabled: true,
        smoothing_level: 0.35,
        ..StrokeStyle::pen("#111111", 8.0)
    }
}
