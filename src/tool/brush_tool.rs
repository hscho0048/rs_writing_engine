use crate::stroke::stroke_style::StrokeStyle;

pub fn default_style() -> StrokeStyle {
    StrokeStyle {
        opacity: 0.92,
        pressure_enabled: true,
        tilt_enabled: true,
        smoothing_level: 0.75,
        ..StrokeStyle::pen("#000000", 12.0)
    }
}
