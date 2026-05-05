use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::tool::tool_type::ToolType;

use super::stroke_metrics;
use super::stroke_point::StrokePoint;
use super::stroke_style::StrokeStyle;

static STROKE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

pub fn next_stroke_id() -> String {
    let id = STROKE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("stroke_{id:016}")
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub stroke_id: String,
    pub page_id: String,
    pub tool_type: ToolType,
    pub style: StrokeStyle,
    pub points: Vec<StrokePoint>,
    pub bounding_box: Rect,
    pub created_at: u64,
    pub updated_at: u64,
    pub audio_time_ms: Option<u64>,
    pub owner_id: Option<String>,
}

impl Stroke {
    pub fn new(
        stroke_id: String,
        page_id: String,
        tool_type: ToolType,
        style: StrokeStyle,
        points: Vec<StrokePoint>,
        created_at: u64,
    ) -> Self {
        let bounding_box = stroke_metrics::bounding_box(&points).inflate(style.width / 2.0);
        Self {
            stroke_id,
            page_id,
            tool_type,
            style,
            points,
            bounding_box,
            created_at,
            updated_at: created_at,
            audio_time_ms: None,
            owner_id: None,
        }
    }

    pub fn refresh_metrics(&mut self) {
        self.bounding_box =
            stroke_metrics::bounding_box(&self.points).inflate(self.style.width / 2.0);
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}
