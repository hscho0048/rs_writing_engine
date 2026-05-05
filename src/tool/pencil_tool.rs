use crate::stroke::stroke_style::StrokeStyle;

pub fn default_style() -> StrokeStyle {
    StrokeStyle {
        pressure_enabled: true,
        tilt_enabled: true,
        smoothing_level: 0.55,
        ..StrokeStyle::pen("#333333", 3.0)
    }
}
