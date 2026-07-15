use serde::{Deserialize, Serialize};

use crate::tool::tool_type::ToolType;

use super::stroke_point::StrokePoint;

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
        }
    }

    pub fn effective_width(&self, pressure: f32) -> f32 {
        if !self.pressure_enabled {
            return self.width;
        }
        let clamped = pressure.clamp(0.05, 1.0);
        self.width * pressure_curve(clamped, 0.62, 0.42, 0.72)
    }

    pub fn effective_width_for_point(&self, tool_type: &ToolType, point: &StrokePoint) -> f32 {
        if !self.pressure_enabled && !self.tilt_enabled {
            return self.width.max(0.1);
        }

        let pressure = if self.pressure_enabled {
            point.pressure.clamp(0.05, 1.0)
        } else {
            1.0
        };
        let speed = point.speed.max(0.0);
        let speed_norm = (speed / 1800.0).clamp(0.0, 1.0);
        let tilt = if self.tilt_enabled {
            ((point.tilt_x * point.tilt_x + point.tilt_y * point.tilt_y).sqrt() / 90.0)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };

        // Per-tool: the pressure/tilt/speed width factor and the min/max factor
        // bounds (as multiples of the base width).
        let (factor, min_ratio, max_ratio) = match tool_type {
            ToolType::Ballpoint => {
                let pressure_factor = pressure_curve(pressure, 0.68, 0.40, 0.72);
                (pressure_factor * (1.0 - speed_norm * 0.025), 0.58, 1.14)
            }
            ToolType::Pen => {
                let pressure_factor = pressure_curve(pressure, 0.78, 0.30, 0.78);
                (pressure_factor * (1.0 - speed_norm * 0.03), 0.62, 1.18)
            }
            ToolType::FountainPen => {
                let pressure_factor = pressure_curve(pressure, 0.26, 1.12, 0.70);
                (
                    pressure_factor * (1.0 + tilt * 0.38) * (1.0 - speed_norm * 0.12),
                    0.24,
                    1.72,
                )
            }
            ToolType::Pencil => {
                let pressure_factor = pressure_curve(pressure, 0.48, 0.52, 0.64);
                (
                    pressure_factor * (1.0 + tilt * 0.22) * (1.0 - speed_norm * 0.04),
                    0.42,
                    1.34,
                )
            }
            ToolType::Highlighter => (1.0, 1.0, 1.0),
            _ => (pressure_curve(pressure, 0.62, 0.42, 0.72), 0.45, 1.45),
        };

        // Scale the deviation from base width by the global sensitivity. sens=1.0
        // reproduces the tuned curve exactly (identity); 0.0 collapses to constant
        // width; >1.0 exaggerates. The min/max bounds scale the same way so a
        // higher sensitivity can actually reach the wider range.
        let sensitivity = self.pressure_sensitivity.clamp(0.0, 3.0);
        let adjusted = 1.0 + sensitivity * (factor - 1.0);
        let low = 1.0 + sensitivity * (min_ratio - 1.0);
        let high = 1.0 + sensitivity * (max_ratio - 1.0);
        let min_width = (self.width * low).max(0.25);
        let max_width = (self.width * high).max(0.35);
        (self.width * adjusted).clamp(min_width, max_width.max(min_width))
    }
}

fn pressure_curve(pressure: f32, floor: f32, range: f32, gamma: f32) -> f32 {
    floor + pressure.clamp(0.05, 1.0).powf(gamma) * range
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::tool::tool_type::ToolType;

    fn pen_point(pressure: f32) -> StrokePoint {
        let mut point = StrokePoint::new(0.0, 0.0, 0);
        point.pressure = pressure;
        point
    }

    fn pen_style(sensitivity: f32) -> StrokeStyle {
        let mut style = StrokeStyle::pen("#000000", 4.0);
        style.pressure_sensitivity = sensitivity;
        style
    }

    #[test]
    fn sensitivity_one_matches_the_tuned_curve() {
        // Pen at full pressure: 0.78 + 1^0.78 * 0.30 = 1.08 → 4.0 * 1.08 = 4.32.
        let width = pen_style(1.0).effective_width_for_point(&ToolType::Pen, &pen_point(1.0));
        assert!((width - 4.32).abs() < 1e-3, "got {width}");
    }

    #[test]
    fn zero_sensitivity_is_constant_width() {
        let style = pen_style(0.0);
        let light = style.effective_width_for_point(&ToolType::Pen, &pen_point(0.05));
        let heavy = style.effective_width_for_point(&ToolType::Pen, &pen_point(1.0));
        assert!((light - 4.0).abs() < 1e-3, "light {light}");
        assert!((heavy - 4.0).abs() < 1e-3, "heavy {heavy}");
    }

    #[test]
    fn higher_sensitivity_widens_the_pressure_response() {
        let point = pen_point(1.0);
        let base = pen_style(1.0).effective_width_for_point(&ToolType::Pen, &point);
        let strong = pen_style(2.0).effective_width_for_point(&ToolType::Pen, &point);
        assert!(strong > base, "strong {strong} vs base {base}");
    }

    #[test]
    fn missing_sensitivity_field_defaults_to_one() {
        // A style serialized before pressure_sensitivity existed must round-trip to 1.0.
        let json = r##"{"color":"#000000","width":4.0,"opacity":1.0,"blend_mode":"normal","is_highlighter":false,"pressure_enabled":true,"tilt_enabled":false,"smoothing_level":0.08}"##;
        let style: StrokeStyle = serde_json::from_str(json).unwrap();
        assert_eq!(style.pressure_sensitivity, 1.0);
    }
}
