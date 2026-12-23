use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::render::render_item::TessellationCache;
use crate::tool::tool_type::ToolType;

use super::stroke_metrics;
use super::stroke_point::StrokePoint;
use super::stroke_style::{tilt_orientation, StrokeStyle};
use super::width_model::{point_amount, shade_amount, PENCIL_GRIP_FADE, PENCIL_SHADE_FADE, SAVED_PENCIL_SHADE_FADE};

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
    /// advanced by `PageData::rotate_clockwise`. `ToolType::FountainPen` uses it
    /// too, for the angle of its nib; every other tool's ink rotates through its
    /// points alone. `skip_serializing_if`
    /// keeps documents without a rotated text anchor byte-identical to before.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub text_rotation: f32,
    /// Bold typed text. Only `ToolType::Text` uses it; font size is
    /// `style.width` and colour `style.color`. Skipped when false so existing
    /// documents stay byte-identical.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub text_bold: bool,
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
        let bounding_box =
            stroke_metrics::bounding_box(&points).inflate(style.bounds_pad(&tool_type));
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
            text_bold: false,
            tessellation: TessellationCache::default(),
        }
    }

    /// The box typed text covers, as the hosts draw it (render-painters.js):
    /// top-left anchor, at least 14 px, 1.25 line height, turned about the
    /// anchor by `text_rotation`. `None` for ink and empty anchors.
    pub fn text_extent(&self) -> Option<Rect> {
        if !matches!(self.tool_type, ToolType::Text) {
            return None;
        }
        let text = self.text.as_deref().filter(|text| !text.is_empty())?;
        let anchor = self.points.first()?;
        let size = self.style.width.max(14.0);
        // ponytail: estimated advances (CJK and other wide scripts 1 em, the
        // rest 0.6 em); the engine has no font to measure with.
        let advance = |c: char| if c >= '\u{1100}' { 1.0 } else { 0.6 };
        let longest = text
            .split('\n')
            .map(|line| line.chars().map(advance).sum::<f32>())
            .fold(0.0, f32::max);
        let width = (longest * size).max(size);
        let height = text.split('\n').count() as f32 * size * 1.25;
        let (x, y) = (anchor.x, anchor.y);
        Some(match self.text_rotation.rem_euclid(360.0) as u32 {
            90 => Rect::new(x - height, y, height, width),
            180 => Rect::new(x - width, y - height, width, height),
            270 => Rect::new(x, y - width, height, width),
            _ => Rect::new(x, y, width, height),
        })
    }

    /// What hit tests and selection boxes use. `bounding_box` already is that
    /// for ink; text saved before `text_extent` existed still carries the
    /// anchor's box, and rewriting it on load would dirty every such note.
    pub fn hit_bounds(&self) -> Rect {
        self.text_extent().unwrap_or(self.bounding_box)
    }

    pub fn refresh_metrics(&mut self) {
        self.bounding_box = self.text_extent().unwrap_or_else(|| {
            stroke_metrics::bounding_box(&self.points)
                .inflate(self.style.bounds_pad(&self.tool_type))
        });
        // Geometry/width changed, so the cached tessellation is now stale.
        self.tessellation.invalidate();
    }

    /// The opacity the stroke is drawn at. Pencil with tilt dynamics is darkest on
    /// its point and lays down lighter "side of the lead" coverage, by the mean over
    /// its points. Everything else is `style.opacity` unchanged.
    pub fn effective_opacity(&self) -> f32 {
        effective_opacity(&self.tool_type, &self.style, &self.points)
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}
/// How far the point of an upright pencil fills the gaps of the paper's grain, 0 to
/// 1 (render-pencil.js `pencilGrainFill`, same 0.75).
pub(crate) fn pencil_grain_fill(stroke: &Stroke) -> f32 {
    if !stroke.style.nib_follows_tilt || stroke.points.is_empty() {
        return 0.0;
    }
    let total: f32 = stroke.points.iter().map(|point| point_amount(point).unwrap_or(0.0)).sum();
    0.75 * total / stroke.points.len() as f32
}

/// The body of [`Stroke::effective_opacity`], shared with the stroke builder.
pub(crate) fn effective_opacity(tool: &ToolType, style: &StrokeStyle, points: &[StrokePoint]) -> f32 {
    if !style.tilt_dynamics_active() || !matches!(tool, ToolType::Pencil) || points.is_empty() {
        return style.opacity;
    }
    let count = points.len() as f32;
    let (shade, on_point): (f32, f32) = points.iter().fold((0.0, 0.0), |(shade, on_point), point| {
        (
            shade + shade_amount(tilt_orientation(point).1),
            on_point + point_amount(point).unwrap_or(1.0),
        )
    });
    if !style.nib_follows_tilt {
        return style.opacity * (1.0 - SAVED_PENCIL_SHADE_FADE * shade / count);
    }
    style.opacity
        * (1.0 - PENCIL_SHADE_FADE * shade / count)
        * (1.0 - PENCIL_GRIP_FADE * (1.0 - on_point / count))
}

