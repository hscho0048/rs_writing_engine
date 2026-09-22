use crate::stroke::stroke_style::{BlendMode, StrokeStyle};

pub fn default_style() -> StrokeStyle {
    StrokeStyle {
        opacity: 0.96,
        blend_mode: BlendMode::Multiply,
        pressure_enabled: true,
        tilt_enabled: true,
        smoothing_level: 0.12,
        ..StrokeStyle::pen("#3f403d", 3.0)
    }
}
