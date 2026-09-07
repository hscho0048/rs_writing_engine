use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::render::render_item::TessellationCache;
use crate::tool::tool_type::ToolType;

use super::stroke_metrics;
use super::stroke_point::StrokePoint;
use super::stroke_style::StrokeStyle;

static STROKE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

pub fn next_stroke_id() -> String {
    let id = STROKE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("stroke_{id:016}")
}

pub fn reserve_stroke_sequence_after<'a>(stroke_ids: impl IntoIterator<Item = &'a str>) {
    let Some(max_id) = stroke_ids
        .into_iter()
        .filter_map(parse_generated_stroke_id)
        .max()
    else {
        return;
    };
    let target = max_id.saturating_add(1);
    let mut current = STROKE_SEQUENCE.load(Ordering::Relaxed);
    while current < target {
        match STROKE_SEQUENCE.compare_exchange_weak(
            current,
            target,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(actual) => current = actual,
        }
    }
}

fn parse_generated_stroke_id(stroke_id: &str) -> Option<u64> {
    stroke_id.strip_prefix("stroke_")?.parse().ok()
}

pub(crate) fn is_zero_f32(value: &f32) -> bool {
    *value == 0.0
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
    /// Audio recording session this stroke was written during. `serde(default)`
    /// keeps documents saved before audio support loading unchanged.
    #[serde(default)]
    pub audio_session_id: Option<String>,
    pub owner_id: Option<String>,
    /// Typed text content for `ToolType::Text` anchors. `serde(default)` keeps
    /// documents saved before text support unchanged (they load as `None`).
    #[serde(default)]
    pub text: Option<String>,
    /// Whole-quarter-turn rotation of the typed glyphs, in degrees (0/90/180/270),
    /// advanced by `PageData::rotate_clockwise`. Only `ToolType::Text` uses it —
    /// every other tool's ink rotates through its points alone. `skip_serializing_if`
    /// keeps documents without a rotated text anchor byte-identical to before.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub text_rotation: f32,
    /// Cached tessellation (see `TessellationCache`). Derived data — never
    /// serialized, ignored in equality, and rebuilt lazily on render.
    #[serde(skip)]
    pub tessellation: TessellationCache,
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
        let bounding_box = stroke_metrics::bounding_box(&points).inflate(style.width * 0.8);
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
            audio_session_id: None,
            owner_id: None,
            text: None,
            text_rotation: 0.0,
            tessellation: TessellationCache::default(),
        }
    }

    pub fn refresh_metrics(&mut self) {
        self.bounding_box =
            stroke_metrics::bounding_box(&self.points).inflate(self.style.width * 0.8);
        // Geometry/width changed, so the cached tessellation is now stale.
        self.tessellation.invalidate();
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}
