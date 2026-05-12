use crate::tool::tool_type::ToolType;

use super::stroke::{next_stroke_id, Stroke};
use super::stroke_point::StrokePoint;
use super::stroke_smoothing;
use super::stroke_style::StrokeStyle;

#[derive(Clone, Debug)]
pub struct StrokeBuilder {
    stroke_id: String,
    page_id: String,
    tool_type: ToolType,
    style: StrokeStyle,
    points: Vec<StrokePoint>,
    created_at: u64,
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
            created_at,
        }
    }

    pub fn add_point(&mut self, point: StrokePoint) {
        if let Some(last) = self.points.last() {
            let dx = last.x - point.x;
            let dy = last.y - point.y;
            if (dx * dx + dy * dy).sqrt() < 0.1 {
                return;
            }
        }
        self.points.push(point);
    }

    pub fn tap_point(mut self, point: StrokePoint) -> Self {
        self.add_point(point);
        self
    }

    pub fn point_count(&self) -> usize {
        self.points.len()
    }

    pub fn build_preview(&self) -> Stroke {
        let points = self.smoothed_points();
        Stroke::new(
            self.stroke_id.clone(),
            self.page_id.clone(),
            self.tool_type.clone(),
            self.style.clone(),
            points,
            self.created_at,
        )
    }

    pub fn build_line_preview(&self) -> Option<Stroke> {
        let points = self.line_points()?;
        Some(Stroke::new(
            self.stroke_id.clone(),
            self.page_id.clone(),
            self.tool_type.clone(),
            self.style.clone(),
            points,
            self.created_at,
        ))
    }

    pub fn finish(self) -> Option<Stroke> {
        if self.points.is_empty() {
            return None;
        }

        let points = self.smoothed_points();
        Some(Stroke::new(
            self.stroke_id,
            self.page_id,
            self.tool_type,
            self.style,
            points,
            self.created_at,
        ))
    }

    pub fn finish_line(self) -> Option<Stroke> {
        let points = self.line_points()?;
        Some(Stroke::new(
            self.stroke_id,
            self.page_id,
            self.tool_type,
            self.style,
            points,
            self.created_at,
        ))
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
        let radius = if self.style.smoothing_level >= 0.95 {
            2
        } else if self.style.smoothing_level >= 0.85 {
            1
        } else {
            0
        };
        stroke_smoothing::moving_average(&self.points, radius)
    }
}
