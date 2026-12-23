use crate::render::render_item::RenderItem;
use crate::tool::tool_type::ToolType;

use crate::geometry::Rect;

use super::stroke::{effective_opacity, next_stroke_id, Stroke};
use super::stroke_point::StrokePoint;
use super::stroke_smoothing;
use super::stroke_style::StrokeStyle;

/// Box-average radius applied at smoothing_level 1.0. The level maps onto
/// 0..=MAX_SMOOTHING_RADIUS continuously (see `smoothing_radius`), so the
/// Settings smoothing slider has a visible effect across its whole range.
/// frontend/screens/editor/editor-prediction.js mirrors this constant.
const MAX_SMOOTHING_RADIUS: usize = 4;

#[derive(Clone, Debug)]
pub struct StrokeBuilder {
    stroke_id: String,
    page_id: String,
    tool_type: ToolType,
    style: StrokeStyle,
    points: Vec<StrokePoint>,
    smoothed_points: Vec<StrokePoint>,
    point_bounds: Option<Rect>,
    preview_emitted_point_count: usize,
    created_at: u64,
    audio_session_id: Option<String>,
    audio_time_ms: Option<u64>,
}

impl StrokeBuilder {
    pub fn new(
        page_id: impl Into<String>,
        tool_type: ToolType,
        style: StrokeStyle,
        created_at: u64,
    ) -> Self {
        Self {
            stroke_id: next_stroke_id(),
            page_id: page_id.into(),
            tool_type,
            style,
            points: Vec::new(),
            smoothed_points: Vec::new(),
            point_bounds: None,
            preview_emitted_point_count: 0,
            created_at,
            audio_session_id: None,
            audio_time_ms: None,
        }
    }

    /// Attach the active audio recording session (if any) so the preview and
    /// committed stroke both carry the same sync metadata.
    pub fn with_audio_metadata(mut self, session_id: Option<String>, time_ms: Option<u64>) -> Self {
        self.audio_session_id = session_id;
        self.audio_time_ms = time_ms;
        self
    }

    fn apply_audio_metadata(&self, mut stroke: Stroke) -> Stroke {
        stroke.audio_session_id = self.audio_session_id.clone();
        stroke.audio_time_ms = self.audio_time_ms;
        stroke
    }

    pub fn add_point(&mut self, point: StrokePoint) {
        if let Some(last) = self.points.last() {
            let dx = last.x - point.x;
            let dy = last.y - point.y;
            if dx * dx + dy * dy < 0.01 {
                return;
            }
        }
        self.point_bounds = Some(match self.point_bounds {
            Some(bounds) => {
                let left = bounds.x.min(point.x);
                let top = bounds.y.min(point.y);
                let right = bounds.right().max(point.x);
                let bottom = bounds.bottom().max(point.y);
                Rect::new(left, top, right - left, bottom - top)
            }
            None => Rect::new(point.x, point.y, 0.0, 0.0),
        });
        self.points.push(point);
        self.refresh_smoothed_tail();
    }

    pub fn tap_point(mut self, point: StrokePoint) -> Self {
        self.add_point(point);
        self
    }

    pub fn point_count(&self) -> usize {
        self.points.len()
    }

    /// What a cancelled stroke needs so the host can un-draw it: the page it was
    /// on, the id its preview items carried, and the region they dirtied.
    /// Consumed by `WritingEngine::discard_active_stroke`.
    pub fn discarded_preview(&self) -> (String, String, Rect) {
        (
            self.page_id.clone(),
            self.stroke_id.clone(),
            self.point_bounds
                .unwrap_or_default()
                .inflate(self.style.bounds_pad(&self.tool_type)),
        )
    }

    /// The raw captured points (pre-smoothing, pre-line-collapse). #7:
    /// lets a caller (the shape tool) classify the gesture before deciding
    /// how to consume the builder.
    pub fn points(&self) -> &[StrokePoint] {
        &self.points
    }

    /// The style this stroke is being drawn with. Lets a caller (scribble-to-erase)
    /// read the in-flight width without consuming the builder.
    pub(crate) fn style(&self) -> &StrokeStyle {
        &self.style
    }

    pub fn build_preview(&self) -> Stroke {
        let points = self.smoothed_points();
        self.apply_audio_metadata(Stroke::new(
            self.stroke_id.clone(),
            self.page_id.clone(),
            self.tool_type.clone(),
            self.style.clone(),
            points,
            self.created_at,
        ))
    }

    pub fn build_line_preview(&self) -> Option<Stroke> {
        let points = self.line_points()?;
        Some(self.apply_audio_metadata(Stroke::new(
            self.stroke_id.clone(),
            self.page_id.clone(),
            self.tool_type.clone(),
            self.style.clone(),
            points,
            self.created_at,
        )))
    }

    pub fn build_preview_delta(&mut self) -> Option<Stroke> {
        let point_count = self.smoothed_points.len();
        if point_count <= self.preview_emitted_point_count {
            return None;
        }
        // A fountain pen point's width reads both its neighbours, so the last
        // point sent goes again now that it has a next one.
        let reads_direction =
            self.tool_type == ToolType::FountainPen && self.style.tilt_dynamics_active();
        let start_index = self
            .preview_emitted_point_count
            .saturating_sub(self.smoothing_radius() + usize::from(reads_direction));
        self.preview_emitted_point_count = point_count;
        let points = self.smoothed_points[start_index..].to_vec();
        let mut stroke = Stroke::new(
            self.stroke_id.clone(),
            self.page_id.clone(),
            self.tool_type.clone(),
            self.style.clone(),
            points,
            self.created_at,
        );
        if let Some(bounds) = self.point_bounds {
            stroke.bounding_box = bounds.inflate(self.style.bounds_pad(&self.tool_type));
        }
        if reads_direction && start_index > 0 {
            // Widths from the whole stroke's neighbours, not the cut tail's.
            let mut widths =
                RenderItem::tessellate(&stroke, &self.smoothed_points[start_index - 1..]);
            widths.remove(0);
            stroke.tessellation.get_or_fill(|| widths);
        }
        Some(self.apply_audio_metadata(stroke))
    }

    /// The whole stroke's `Stroke::effective_opacity`, for a preview delta, which
    /// holds only the tail.
    // ponytail: O(points) per packet, only for a tilting pencil; keep a running
    // shade sum if long shading strokes lag.
    pub(crate) fn opacity(&self) -> f32 {
        effective_opacity(&self.tool_type, &self.style, &self.smoothed_points)
    }

    pub fn mark_preview_emitted(&mut self) {
        self.preview_emitted_point_count = self.smoothed_points.len();
    }

    pub fn preview_emitted_point_count(&self) -> usize {
        self.preview_emitted_point_count
    }

    pub fn finish(self) -> Option<Stroke> {
        if self.points.is_empty() {
            return None;
        }

        let points = self.smoothed_points();
        let stroke = Stroke::new(
            self.stroke_id.clone(),
            self.page_id.clone(),
            self.tool_type.clone(),
            self.style.clone(),
            points,
            self.created_at,
        );
        Some(self.apply_audio_metadata(stroke))
    }

    pub fn finish_line(self) -> Option<Stroke> {
        let points = self.line_points()?;
        let stroke = Stroke::new(
            self.stroke_id.clone(),
            self.page_id.clone(),
            self.tool_type.clone(),
            self.style.clone(),
            points,
            self.created_at,
        );
        Some(self.apply_audio_metadata(stroke))
    }

    /// #7: like `finish_line`, but consumes an explicit, already-classified point
    /// list (e.g. a normalized rectangle outline) instead of collapsing to the
    /// first/last captured point. `None` for an empty list, mirroring
    /// `finish`/`finish_line`'s "nothing captured" behavior.
    pub fn finish_shape(self, points: Vec<StrokePoint>) -> Option<Stroke> {
        if points.is_empty() {
            return None;
        }
        let stroke = Stroke::new(
            self.stroke_id.clone(),
            self.page_id.clone(),
            self.tool_type.clone(),
            self.style.clone(),
            points,
            self.created_at,
        );
        Some(self.apply_audio_metadata(stroke))
    }

    /// Hold-to-snap preview: this stroke's id and audio metadata with an
    /// explicit tool, style and point list, without consuming the builder.
    pub fn build_as(
        &self,
        tool_type: ToolType,
        style: StrokeStyle,
        points: Vec<StrokePoint>,
    ) -> Stroke {
        self.apply_audio_metadata(Stroke::new(
            self.stroke_id.clone(),
            self.page_id.clone(),
            tool_type,
            style,
            points,
            self.created_at,
        ))
    }

    /// The committing (consuming) variant of `build_as`.
    pub fn finish_as(
        self,
        tool_type: ToolType,
        style: StrokeStyle,
        points: Vec<StrokePoint>,
    ) -> Stroke {
        self.build_as(tool_type, style, points)
    }

    fn line_points(&self) -> Option<Vec<StrokePoint>> {
        let first = self.points.first()?.clone();
        let last = self.points.last().cloned().unwrap_or_else(|| first.clone());
        Some(if self.points.len() == 1 {
            vec![first]
        } else {
            vec![first, last]
        })
    }

    fn smoothed_points(&self) -> Vec<StrokePoint> {
        if self.smoothed_points.len() == self.points.len() {
            return self.smoothed_points.clone();
        }
        stroke_smoothing::moving_average(&self.points, self.smoothing_radius())
    }

    // Scales continuously with the level instead of the old three bands
    // (>=0.95 -> 2, >=0.85 -> 1, else 0), which collapsed the whole 0-100
    // Settings slider into three outcomes regardless of what the frontend sent.
    // The level is clamped because it arrives over the set_tool_style IPC
    // boundary; a NaN level casts to 0, i.e. no smoothing.
    fn smoothing_radius(&self) -> usize {
        let level = self.style.smoothing_level.clamp(0.0, 1.0);
        (level * MAX_SMOOTHING_RADIUS as f32).round() as usize
    }

    fn refresh_smoothed_tail(&mut self) {
        let point_count = self.points.len();
        let start_index = self
            .smoothed_points
            .len()
            .saturating_sub(self.smoothing_radius() + 1);
        self.smoothed_points.truncate(start_index.min(point_count));
        while self.smoothed_points.len() < point_count {
            let index = self.smoothed_points.len();
            self.smoothed_points.push(stroke_smoothing::smoothed_point(
                &self.points,
                index,
                self.smoothing_radius(),
            ));
        }
        stroke_smoothing::refresh_speed_from(
            &mut self.smoothed_points,
            start_index.saturating_sub(1),
        );
    }
}

/// #7: point-to-chord distance, used by shape::shape_fit's line-fit scoring.
pub(crate) fn perpendicular_distance(point: &StrokePoint, a: &StrokePoint, b: &StrokePoint) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let length = (dx * dx + dy * dy).sqrt();
    if length < f32::EPSILON {
        let ddx = point.x - a.x;
        let ddy = point.y - a.y;
        return (ddx * ddx + ddy * ddy).sqrt();
    }
    (dx * (point.y - a.y) - dy * (point.x - a.x)).abs() / length
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::tool_type::ToolType;

    #[test]
    fn smoothing_radius_scales_continuously_with_the_level() {
        let radius_for = |level: f32| {
            let mut style = StrokeStyle::pen("#111", 4.0);
            style.smoothing_level = level;
            StrokeBuilder::new("page_001", ToolType::Ballpoint, style, 1).smoothing_radius()
        };
        assert_eq!(radius_for(0.0), 0);
        assert_eq!(radius_for(1.0), MAX_SMOOTHING_RADIUS);
        // Settings slider 20/50/80 (level = slider / 100) must land on distinct
        // radii; the old three-band mapping collapsed them onto one outcome.
        assert_eq!(radius_for(0.20), 1);
        assert_eq!(radius_for(0.50), 2);
        assert_eq!(radius_for(0.80), 3);
        // The level crosses the set_tool_style IPC boundary: out-of-range and
        // NaN values clamp instead of producing an absurd averaging window.
        assert_eq!(radius_for(9.0), MAX_SMOOTHING_RADIUS);
        assert_eq!(radius_for(-1.0), 0);
        assert_eq!(radius_for(f32::NAN), 0);
    }

    #[test]
    fn incremental_smoothing_matches_full_rebuild() {
        let mut style = StrokeStyle::pen("#111", 4.0);
        style.smoothing_level = 1.0;
        let mut builder = StrokeBuilder::new("page_001", ToolType::Ballpoint, style, 1);
        for index in 0..12 {
            builder.add_point(StrokePoint::new(index as f32 * 2.0, index as f32, index));
            assert_eq!(
                builder.smoothed_points,
                stroke_smoothing::moving_average(&builder.points, MAX_SMOOTHING_RADIUS)
            );
        }
    }

    #[test]
    fn preview_delta_only_contains_the_changed_tail() {
        let mut builder = StrokeBuilder::new(
            "page_001",
            ToolType::Ballpoint,
            StrokeStyle::pen("#111", 4.0),
            1,
        );
        for index in 0..8 {
            builder.add_point(StrokePoint::new(index as f32, 0.0, index));
        }
        let _ = builder.build_preview();
        builder.mark_preview_emitted();
        builder.add_point(StrokePoint::new(8.0, 0.0, 8));
        let delta = builder.build_preview_delta().expect("new point delta");
        assert_eq!(delta.points.len(), 1);
        assert_eq!(delta.points[0].x, 8.0);
        assert!(builder.build_preview_delta().is_none());
    }

    // R4: dx*dx+dy*dy < 0.01 must reject/accept exactly what (dx*dx+dy*dy).sqrt() < 0.1
    // did, for the same inputs, since sqrt is monotonic and 0.1^2 == 0.01.
    #[test]
    fn add_point_dedup_matches_the_old_sqrt_threshold() {
        let mut builder = StrokeBuilder::new(
            "page_001",
            ToolType::Ballpoint,
            StrokeStyle::pen("#111", 4.0),
            1,
        );
        builder.add_point(StrokePoint::new(0.0, 0.0, 0));
        // distance ~0.099 < 0.1 (old sqrt threshold) -> still dropped.
        builder.add_point(StrokePoint::new(0.099, 0.0, 1));
        assert_eq!(builder.point_count(), 1, "point within the old sqrt threshold is still deduped");
        // distance ~0.11 > 0.1 -> still kept.
        builder.add_point(StrokePoint::new(0.11, 0.0, 2));
        assert_eq!(builder.point_count(), 2, "point past the old sqrt threshold is still kept");
    }

    // finish_line already returns just [first, last] or a single point, so it
    // was never subject to simplification and stays that way.
    #[test]
    fn finish_line_is_not_simplified() {
        let mut builder = StrokeBuilder::new(
            "page_001",
            ToolType::Ballpoint,
            StrokeStyle::pen("#111", 4.0),
            1,
        );
        builder.add_point(StrokePoint::new(0.0, 0.0, 0));
        builder.add_point(StrokePoint::new(5.0, 0.0, 1));
        builder.add_point(StrokePoint::new(10.0, 0.0, 2));
        let stroke = builder.finish_line().expect("line stroke");
        assert_eq!(stroke.points.len(), 2);
    }
}
