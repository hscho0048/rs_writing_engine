use std::cell::RefCell;

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::stroke::stroke::Stroke;
use crate::stroke::stroke_point::StrokePoint;
use crate::stroke::stroke_style::BlendMode;
use crate::tool::tool_type::ToolType;

use super::ink_path::{self, InkPath};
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

/// Per-stroke cache of the tessellated `render_points` and the built ink path.
/// Tessellation runs every point through `effective_width_for_point` (a `powf`
/// per point), so a full-page render that re-tessellated every committed stroke
/// each frame was the #9b hot spot; path construction (v2-2a) is heavier still —
/// resample, Chaikin, taper, then a formatted SVG string. Both are filled lazily
/// on first use and dropped whenever the stroke's geometry/width changes
/// (`Stroke::refresh_metrics`). Derived data: excluded from equality and never
/// serialized (the field on `Stroke` is `#[serde(skip)]`).
///
/// The two slots fill independently because previews want only the first: a wet
/// stroke re-renders every frame and the host builds its own preview geometry,
/// so paying for a committed path there would be pure waste.
#[derive(Default)]
pub struct TessellationCache {
    points: RefCell<Option<Vec<RenderPoint>>>,
    // `Option<Option<_>>`: the outer is "has this been computed", the inner is
    // "does this tool produce a path at all".
    ink_path: RefCell<Option<Option<InkPath>>>,
}

impl TessellationCache {
    fn get_or_fill(&self, compute: impl FnOnce() -> Vec<RenderPoint>) -> Vec<RenderPoint> {
        let mut slot = self.points.borrow_mut();
        slot.get_or_insert_with(compute).clone()
    }

    fn ink_path_or_fill(&self, compute: impl FnOnce() -> Option<InkPath>) -> Option<InkPath> {
        let mut slot = self.ink_path.borrow_mut();
        slot.get_or_insert_with(compute).clone()
    }

    /// Drop the cached tessellation so the next render recomputes it.
    pub fn invalidate(&self) {
        self.points.borrow_mut().take();
        self.ink_path.borrow_mut().take();
    }
}

// A clone starts empty and refills on demand rather than copying derived data.
impl Clone for TessellationCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

// The cache is derived from the stroke's points/style, so two strokes that differ
// only in cache state are still equal.
impl PartialEq for TessellationCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for TessellationCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TessellationCache")
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderItem {
    pub stroke_id: String,
    pub tool_type: ToolType,
    pub color: String,
    pub width: f32,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    /// Preview packets may carry only the changed tail of a stroke.
    // No `skip_serializing_if`: the packet now travels over bincode (#9c), a
    // non-self-describing format where an omitted field desyncs the decoder.
    #[serde(default)]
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
    /// v2-2a: engine-built SVG path data for the stroke's ink, byte-identical to
    /// what the frontend's JS ribbon builder produces (see `render::ink_path`).
    /// `None` for previews (the host owns wet ink) and for tools that draw no
    /// ribbon (eraser, lasso, shape, text).
    ///
    /// No `skip_serializing_if`, for the same reason `points_start` has none: the
    /// packet travels over bincode, a non-self-describing format where an omitted
    /// field desyncs the decoder. `None` costs one tag byte.
    #[serde(default)]
    pub path_d: Option<String>,
    /// The ribbon's round joins and end caps, a separate filled path so its
    /// nonzero winding never interacts with the quads'. `None` for the
    /// constant-width and fountain-nib branches, which emit a single path.
    #[serde(default)]
    pub path_joins: Option<String>,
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
        points: &[StrokePoint],
        points_start: Option<usize>,
        is_preview: bool,
    ) -> Self {
        // `points` is always the stroke's full point list (both callers pass
        // `&stroke.points`), so the per-stroke tessellation cache is always valid
        // here; fill it once and copy on subsequent renders.
        let render_points = stroke
            .tessellation
            .get_or_fill(|| Self::tessellate(stroke, points));
        // Committed strokes only: a preview's geometry changes every frame and the
        // host builds its own wet ink, so building a path there would be waste.
        let ink_path = if is_preview {
            None
        } else {
            stroke.tessellation.ink_path_or_fill(|| {
                ink_path::build_ink_path(&stroke.tool_type, stroke.style.width, &render_points)
            })
        };
        Self {
            stroke_id: stroke.stroke_id.clone(),
            tool_type: stroke.tool_type.clone(),
            color: stroke.style.color.clone(),
            width: stroke.style.width,
            opacity: stroke.style.opacity,
            blend_mode: stroke.style.blend_mode.clone(),
            points_start,
            render_points,
            bounding_box: stroke.bounding_box,
            is_preview,
            layer: RenderLayerKind::from_tool(&stroke.tool_type, is_preview),
            audio_time_ms: stroke.audio_time_ms,
            audio_session_id: stroke.audio_session_id.clone(),
            text: stroke.text.clone(),
            path_d: ink_path.as_ref().map(|path| path.d.clone()),
            path_joins: ink_path
                .as_ref()
                .filter(|path| !path.joins.is_empty())
                .map(|path| path.joins.clone()),
        }
    }

    fn tessellate(stroke: &Stroke, points: &[StrokePoint]) -> Vec<RenderPoint> {
        points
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
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::stroke::stroke_style::StrokeStyle;
    use crate::tool::tool_type::ToolType;

    // #9b: a full render fills the per-stroke cache; a geometry edit must drop it so
    // the next render reflects the moved points instead of the stale tessellation.
    #[test]
    fn tessellation_cache_refreshes_after_geometry_change() {
        let mut stroke = Stroke::new(
            "stroke_1".to_string(),
            "page_1".to_string(),
            ToolType::Pen,
            StrokeStyle::pen("#111111", 8.0),
            vec![
                StrokePoint::new(10.0, 10.0, 1),
                StrokePoint::new(20.0, 10.0, 2),
            ],
            1,
        );

        let before = RenderItem::from_stroke(&stroke, false).render_points;
        assert_eq!(before[0].x, 10.0);

        for point in &mut stroke.points {
            point.x += 100.0;
        }
        stroke.refresh_metrics();

        let after = RenderItem::from_stroke(&stroke, false).render_points;
        assert_eq!(after[0].x, 110.0);
    }
}
