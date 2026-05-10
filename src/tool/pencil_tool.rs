use crate::stroke::stroke_style::{BlendMode, StrokeStyle};

pub fn default_style() -> StrokeStyle {
    let mut style = StrokeStyle {
        opacity: 0.82,
        blend_mode: BlendMode::Multiply,
        pressure_enabled: true,
        tilt_enabled: true,
        smoothing_level: 0.12,
        ..StrokeStyle::pen("#333333", 3.0)
    };
    style.width = 3.0;
    style
}
