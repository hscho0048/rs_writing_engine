use serde::{Deserialize, Serialize};

pub use super::width_model::tilt_orientation;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub color: String,
    pub width: f32,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub is_highlighter: bool,
    pub pressure_enabled: bool,
    pub tilt_enabled: bool,
    pub smoothing_level: f32,
    /// Global pressure→width sensitivity. 1.0 = the tuned per-tool curve (the
    /// historical behavior), 0.0 = flat/constant width, >1.0 = exaggerated
    /// thick/thin. serde-defaults to 1.0 so strokes saved before this field
    /// deserialize unchanged.
    #[serde(default = "default_pressure_sensitivity")]
    pub pressure_sensitivity: f32,
    /// Workstream D: pencil side shading and fountain nib direction. Effective
    /// only together with `tilt_enabled`. serde-defaults to false, so older
    /// strokes (and every default tool) render exactly as before.
    #[serde(default)]
    pub tilt_dynamics: bool,
    /// The fountain pen's flat nib is held along the lean of the pen instead of at
    /// its one fixed angle; the pencil is thin and dark on its point and broad and
    /// pale on its side. Set by `StrokeBuilder` on new ink; ink saved without it
    /// keeps the look it was written with.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nib_follows_tilt: bool,
}

fn default_pressure_sensitivity() -> f32 {
    1.0
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self::pen("#000000", 4.0)
    }
}

impl StrokeStyle {
    pub fn pen(color: impl Into<String>, width: f32) -> Self {
        Self {
            color: color.into(),
            width,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            is_highlighter: false,
            pressure_enabled: true,
            tilt_enabled: false,
            smoothing_level: 0.08,
            pressure_sensitivity: 1.0,
            tilt_dynamics: false,
            nib_follows_tilt: false,
        }
    }

    pub fn highlighter(color: impl Into<String>, width: f32) -> Self {
        Self {
            color: color.into(),
            width,
            opacity: 0.45,
            blend_mode: BlendMode::Multiply,
            is_highlighter: true,
            pressure_enabled: false,
            tilt_enabled: false,
            smoothing_level: 0.12,
            pressure_sensitivity: 1.0,
            tilt_dynamics: false,
            nib_follows_tilt: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_sensitivity_field_defaults_to_one() {
        // A style serialized before pressure_sensitivity existed must round-trip to 1.0.
        let json = r##"{"color":"#000000","width":4.0,"opacity":1.0,"blend_mode":"normal","is_highlighter":false,"pressure_enabled":true,"tilt_enabled":false,"smoothing_level":0.08}"##;
        let style: StrokeStyle = serde_json::from_str(json).unwrap();
        assert_eq!(style.pressure_sensitivity, 1.0);
    }

    #[test]
    fn missing_tilt_dynamics_field_defaults_to_false() {
        let json = r##"{"color":"#000000","width":4.0,"opacity":1.0,"blend_mode":"normal","is_highlighter":false,"pressure_enabled":true,"tilt_enabled":true,"smoothing_level":0.08}"##;
        let style: StrokeStyle = serde_json::from_str(json).unwrap();
        assert!(!style.tilt_dynamics);
    }
}
