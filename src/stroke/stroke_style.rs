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
            smoothing_level: 0.45,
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
            smoothing_level: 0.25,
        }
    }

    pub fn effective_width(&self, pressure: f32) -> f32 {
        if !self.pressure_enabled {
            return self.width;
        }
        let clamped = pressure.clamp(0.05, 1.0);
        self.width * (0.55 + clamped * 0.45)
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

        let factor = match tool_type {
            ToolType::Pen | ToolType::Ballpoint | ToolType::Marker => {
                (0.82 + pressure * 0.22) * (1.0 - speed_norm * 0.08)
            }
            ToolType::FountainPen => {
                (0.42 + pressure * 0.70) * (1.0 + tilt * 0.50) * (1.0 - speed_norm * 0.18)
            }
            ToolType::Pencil => {
                (0.36 + pressure * 0.78) * (1.0 + tilt * 0.38) * (1.0 - speed_norm * 0.10)
            }
            ToolType::Brush => {
                (0.18 + pressure.powf(1.35) * 1.42)
                    * (1.0 + tilt * 0.28)
                    * (1.0 - speed_norm * 0.24)
            }
            ToolType::Highlighter => 1.0,
            _ => 0.55 + pressure * 0.45,
        };

        (self.width * factor).clamp(0.35, self.width * 1.85)
    }
}
