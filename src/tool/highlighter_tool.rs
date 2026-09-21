use crate::stroke::stroke_style::{BlendMode, StrokeStyle};

pub fn default_style() -> StrokeStyle {
    StrokeStyle {
        color: "#FFF176".to_string(),
        width: 18.0,
        opacity: 0.45,
        blend_mode: BlendMode::Multiply,
        is_highlighter: true,
        pressure_enabled: false,
        tilt_enabled: false,
        smoothing_level: 0.12,
        pressure_sensitivity: 1.0,
        tilt_dynamics: false,
    }
}
