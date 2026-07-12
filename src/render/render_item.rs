use serde::{Deserialize, Serialize};

use crate::geometry::{Point, Rect};
use crate::stroke::stroke::Stroke;
use crate::stroke::stroke_style::BlendMode;
use crate::tool::tool_type::ToolType;

use super::render_layer::RenderLayerKind;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderPoint {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub width: f32,
    pub speed: f32,
    pub tilt_x: f32,
    pub tilt_y: f32,
    pub azimuth: f32,
    pub altitude: f32,
    pub twist: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderItem {
    pub stroke_id: String,
    pub tool_type: ToolType,
    pub color: String,
    pub width: f32,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub points: Vec<Point>,
    /// Preview packets may carry only the changed tail of a stroke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points_start: Option<usize>,
    #[serde(default)]
    pub render_points: Vec<RenderPoint>,
    pub bounding_box: Rect,
    pub is_preview: bool,
    pub layer: RenderLayerKind,
    /// Audio sync metadata copied from the stroke so the frontend can
    /// highlight and seek without a second engine round-trip.
    #[serde(default)]
    pub audio_time_ms: Option<u64>,
    #[serde(default)]
    pub audio_session_id: Option<String>,
    /// Typed text content for text-layer items (mirrors `Stroke.text`).
    #[serde(default)]
    pub text: Option<String>,
}

impl RenderItem {
    pub fn from_stroke(stroke: &Stroke, is_preview: bool) -> Self {
        Self::from_stroke_points(stroke, &stroke.points, None, is_preview)
    }

    pub fn from_stroke_segment(stroke: &Stroke, start_index: usize, is_preview: bool) -> Self {
        Self::from_stroke_points(stroke, &stroke.points, Some(start_index), is_preview)
    }

    fn from_stroke_points(
        stroke: &Stroke,
        points: &[crate::stroke::stroke_point::StrokePoint],
        points_start: Option<usize>,
        is_preview: bool,
    ) -> Self {
        Self {
            stroke_id: stroke.stroke_id.clone(),
            tool_type: stroke.tool_type.clone(),
            color: stroke.style.color.clone(),
            width: stroke.style.width,
            opacity: stroke.style.opacity,
            blend_mode: stroke.style.blend_mode.clone(),
            points: points
                .iter()
                .map(|point| Point::new(point.x, point.y))
                .collect(),
            points_start,
            render_points: points
                .iter()
                .map(|point| RenderPoint {
                    x: point.x,
                    y: point.y,
                    pressure: point.pressure,
                    width: stroke
                        .style
                        .effective_width_for_point(&stroke.tool_type, point),
                    speed: point.speed,
                    tilt_x: point.tilt_x,
                    tilt_y: point.tilt_y,
                    azimuth: point.azimuth,
                    altitude: point.altitude,
                    twist: point.twist,
                })
                .collect(),
            bounding_box: stroke.bounding_box,
            is_preview,
            layer: RenderLayerKind::from_tool(&stroke.tool_type, is_preview),
            audio_time_ms: stroke.audio_time_ms,
            audio_session_id: stroke.audio_session_id.clone(),
            text: stroke.text.clone(),
        }
    }
}
