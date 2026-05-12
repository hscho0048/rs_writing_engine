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

        let (factor, min_width, max_width) = match tool_type {
            ToolType::Ballpoint => {
                let pressure_factor = pressure_curve(pressure, 0.68, 0.40, 0.72);
                (
                    pressure_factor * (1.0 - speed_norm * 0.025),
                    self.width * 0.58,
                    self.width * 1.14,
                )
            }
            ToolType::Pen | ToolType::Marker => {
                let pressure_factor = pressure_curve(pressure, 0.78, 0.30, 0.78);
                (
                    pressure_factor * (1.0 - speed_norm * 0.03),
                    self.width * 0.62,
                    self.width * 1.18,
                )
            }
            ToolType::FountainPen => {
                let pressure_factor = pressure_curve(pressure, 0.26, 1.12, 0.70);
                (
                    pressure_factor * (1.0 + tilt * 0.38) * (1.0 - speed_norm * 0.12),
                    self.width * 0.24,
                    self.width * 1.72,
                )
            }
            ToolType::Pencil => {
                let pressure_factor = pressure_curve(pressure, 0.48, 0.52, 0.64);
                (
                    pressure_factor * (1.0 + tilt * 0.22) * (1.0 - speed_norm * 0.04),
                    self.width * 0.42,
                    self.width * 1.34,
                )
            }
            ToolType::Highlighter => (1.0, self.width, self.width),
            _ => (
                pressure_curve(pressure, 0.62, 0.42, 0.72),
                self.width * 0.45,
                self.width * 1.45,
            ),
        };

        (self.width * factor).clamp(min_width.max(0.25), max_width.max(0.35))
    }
}

fn pressure_curve(pressure: f32, floor: f32, range: f32, gamma: f32) -> f32 {
    floor + pressure.clamp(0.05, 1.0).powf(gamma) * range
}
