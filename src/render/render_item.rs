use std::cell::RefCell;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::storage::page_data::ImageItem;
use crate::stroke::stroke::Stroke;
use crate::stroke::stroke_point::StrokePoint;
use crate::stroke::stroke_style::{BlendMode, StrokeStyle};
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
/// resample, Chaikin, width limiting, then a formatted SVG string. Both are filled lazily
/// on first use and dropped whenever the stroke's geometry/width changes
/// (`Stroke::refresh_metrics`). Derived data: excluded from equality and never
/// serialized (the field on `Stroke` is `#[serde(skip)]`).
///
/// The two slots fill independently because previews want only the first: a wet
/// stroke re-renders every frame and the host builds its own preview geometry,
/// so paying for a committed path there would be pure waste.
///
/// Both slots hand out shared `Arc`s, so a hit is a refcount bump rather than a
/// copy of every point and path byte (W8). `Arc`, not `Rc`: a `Stroke` lives in
/// the Tauri-managed engine state, which must be `Send`.
#[derive(Default)]
pub struct TessellationCache {
    points: RefCell<Option<Arc<[RenderPoint]>>>,
    // `Option<Option<_>>`: the outer is "has this been computed", the inner is
    // "does this tool produce a path at all".
    ink_path: RefCell<Option<Option<CachedInkPath>>>,
}

/// An [`InkPath`] as the cache hands it out: shared strings, and joins already
/// folded to `None` when empty (the form `RenderItem::path_joins` carries).
#[derive(Clone)]
struct CachedInkPath {
    d: Arc<str>,
    joins: Option<Arc<str>>,
    fill: bool,
}

impl TessellationCache {
    pub(crate) fn get_or_fill(&self, compute: impl FnOnce() -> Vec<RenderPoint>) -> Arc<[RenderPoint]> {
        let mut slot = self.points.borrow_mut();
        slot.get_or_insert_with(|| compute().into()).clone()
    }

    fn ink_path_or_fill(
        &self,
        compute: impl FnOnce() -> Option<InkPath>,
    ) -> Option<CachedInkPath> {
        let mut slot = self.ink_path.borrow_mut();
        slot.get_or_insert_with(|| {
            compute().map(|path| CachedInkPath {
                d: path.d.into(),
                joins: (!path.joins.is_empty()).then(|| path.joins.into()),
                fill: path.fill,
            })
        })
        .clone()
    }

    /// Whether the tessellated points are already computed.
    pub fn is_filled(&self) -> bool {
        self.points.borrow().is_some()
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

/// One stroke, ready to draw.
///
/// **Every geometric field is in page coordinates** — the same space
/// `InputEvent::x`/`y` map into, with the page's own origin at (0, 0) and no
/// viewport scale applied. That holds for `render_points`, `bounding_box`,
/// `path_d` and `path_joins`, and it holds identically however the item was
/// produced: a fresh commit, a full-page rebuild, an undo, an eraser split, a
/// lasso transform. A host that draws into a surface with a different origin
/// (a per-stroke bitmap, say) must move its own transform rather than rebasing
/// the points, because `path_d` is one opaque string and cannot be rebased.
///
/// The one field that is not whole-stroke is `render_points`: when
/// `points_start` is `Some`, the item carries only the stroke's changed tail
/// from that index onward, while `bounding_box` still describes the WHOLE
/// stroke. That combination is what lets a host append points to a wet preview
/// and still know the region to repaint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderItem {
    pub stroke_id: String,
    pub tool_type: ToolType,
    pub color: String,
    pub width: f32,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    /// Index into the stroke's full point list that `render_points` starts at,
    /// when this item carries only the changed tail. `None` means whole stroke.
    // No `skip_serializing_if`: the packet now travels over bincode (#9c), a
    // non-self-describing format where an omitted field desyncs the decoder.
    #[serde(default)]
    pub points_start: Option<usize>,
    /// Tessellated centreline in PAGE coordinates, each point carrying its
    /// effective width. The whole stroke unless `points_start` says otherwise.
    /// Shared with the stroke's tessellation cache; serializes as a plain list.
    #[serde(default)]
    pub render_points: Arc<[RenderPoint]>,
    /// The WHOLE stroke's bounds in page coordinates, width-inflated — even on a
    /// tail-only item, so the host always knows the full region to repaint.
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
    /// v2-2a: engine-built SVG path data for the stroke's ink, in PAGE
    /// coordinates, byte-identical to what the frontend's JS ribbon builder
    /// produces (see `render::ink_path`). `None` for previews (the host owns wet
    /// ink) and for tools that draw no ribbon (eraser, lasso, shape, text).
    ///
    /// No `skip_serializing_if`, for the same reason `points_start` has none: the
    /// packet travels over bincode, a non-self-describing format where an omitted
    /// field desyncs the decoder. `None` costs one tag byte.
    #[serde(default)]
    pub path_d: Option<Arc<str>>,
    /// The ribbon's round joins and end caps in page coordinates, a separate
    /// filled path so its nonzero winding never interacts with the quads'.
    /// `None` for the constant-width and fountain-nib branches, which emit a
    /// single path.
    #[serde(default)]
    pub path_joins: Option<Arc<str>>,
    /// How to paint `path_d`: filled with nonzero winding when true, otherwise
    /// stroked along the centreline at `width` with round caps and joins. Says
    /// so explicitly rather than leaving the host to infer it from `tool_type`.
    /// Meaningless (and false) when `path_d` is `None`.
    #[serde(default)]
    pub path_fill: bool,
    /// v2-2b appearance descriptor: the identity whose hash seeds the pencil's
    /// paper-grain phase. The engine cannot rasterize graphite grain, but it can
    /// own *which* stroke the grain belongs to — the host used to fall back to
    /// `stroke_id` and guess. `Some` only for pencil.
    #[serde(default)]
    pub grain_seed: Option<String>,
    /// Quarter-turn rotation of a text item's glyphs, in degrees (0/90/180/270),
    /// mirroring `Stroke::text_rotation`. The host rotates the glyphs about the
    /// anchor point; 0 for every non-text item.
    ///
    /// No `skip_serializing_if`, for the same reason `points_start` has none: the
    /// packet travels over bincode, a non-self-describing format where an omitted
    /// field desyncs the decoder.
    #[serde(default)]
    pub text_rotation: f32,
    /// Bold typed text (mirrors `Stroke::text_bold`).
    #[serde(default)]
    pub text_bold: bool,
    /// Pen and ballpoint: draw at the point widths however little they vary
    /// (`ink_path::pen_needs_ribbon`). Set for strokes stronger than the
    /// original pressure strength 1; ink saved at that strength keeps its look.
    #[serde(default)]
    pub point_widths: bool,
    /// Fountain pen: the nib is held along the lean of the pen; pencil: its point
    /// fills the paper's grain (`StrokeStyle::nib_follows_tilt`). Last field, so the JS decoder reads it
    /// last (one bincode bool byte).
    #[serde(default)]
    pub nib_follows_tilt: bool,
}

impl RenderItem {
    pub fn from_stroke(stroke: &Stroke, is_preview: bool) -> Self {
        Self::from_stroke_points(stroke, &stroke.points, None, is_preview)
    }

    pub fn from_stroke_segment(stroke: &Stroke, start_index: usize, is_preview: bool) -> Self {
        Self::from_stroke_points(stroke, &stroke.points, Some(start_index), is_preview)
    }

    /// A page image on the `Image` layer. ponytail: no RenderItem schema change —
    /// the asset id rides in `text` and the rotation in `text_rotation`, so the
    /// bincode wire format and geometry snapshots stay byte-identical.
    pub fn from_image(image: &ImageItem) -> Self {
        let style = StrokeStyle::default();
        Self {
            stroke_id: image.image_id.clone(),
            tool_type: ToolType::default(),
            color: style.color,
            width: style.width,
            opacity: style.opacity,
            blend_mode: style.blend_mode,
            points_start: None,
            render_points: Arc::default(),
            bounding_box: image.bounds(),
            is_preview: false,
            layer: RenderLayerKind::Image,
            audio_time_ms: None,
            audio_session_id: None,
            text: Some(image.asset_id.clone()),
            path_d: None,
            path_joins: None,
            path_fill: false,
            grain_seed: None,
            text_rotation: image.rotation,
            text_bold: false,
            point_widths: false,
            nib_follows_tilt: false,
        }
    }

    fn from_stroke_points(
        stroke: &Stroke,
        points: &[StrokePoint],
        points_start: Option<usize>,
        is_preview: bool,
    ) -> Self {
        // `points` is always the stroke's full point list (both callers pass
        // `&stroke.points`), so the per-stroke tessellation cache is always valid
        // here; fill it once and share it on subsequent renders.
        let render_points = stroke
            .tessellation
            .get_or_fill(|| Self::tessellate(stroke, points));
        // Committed strokes only: a preview's geometry changes every frame and the
        // host builds its own wet ink, so building a path there would be waste.
        let point_widths = matches!(stroke.tool_type, ToolType::Pen | ToolType::Ballpoint)
            && stroke.style.pressure_enabled
            && stroke.style.pressure_sensitivity > 1.0;
        let ink_path = if is_preview {
            None
        } else {
            stroke.tessellation.ink_path_or_fill(|| {
                ink_path::build_ink_path_for(
                    &stroke.tool_type,
                    stroke.style.width,
                    &render_points,
                    point_widths,
                    stroke.text_rotation,
                    stroke.style.nib_follows_tilt,
                )
            })
        };
        Self {
            stroke_id: stroke.stroke_id.clone(),
            tool_type: stroke.tool_type.clone(),
            color: stroke.style.color.clone(),
            width: stroke.style.width,
            opacity: stroke.effective_opacity(),
            // Pencil is always multiplied. It used to be the host that knew
            // that (render-core.js special-cased the tool name); the engine says
            // it now, so a style pushed without the flag cannot render graphite
            // as opaque ink.
            blend_mode: if matches!(stroke.tool_type, ToolType::Pencil) {
                BlendMode::Multiply
            } else {
                stroke.style.blend_mode.clone()
            },
            points_start,
            render_points,
            bounding_box: stroke.hit_bounds(),
            is_preview,
            layer: RenderLayerKind::from_tool(&stroke.tool_type, is_preview),
            audio_time_ms: stroke.audio_time_ms,
            audio_session_id: stroke.audio_session_id.clone(),
            text: stroke.text.clone(),
            path_d: ink_path.as_ref().map(|path| path.d.clone()),
            path_joins: ink_path.as_ref().and_then(|path| path.joins.clone()),
            path_fill: ink_path.as_ref().is_some_and(|path| path.fill),
            grain_seed: matches!(stroke.tool_type, ToolType::Pencil)
                .then(|| stroke.stroke_id.clone()),
            text_rotation: stroke.text_rotation,
            text_bold: stroke.text_bold,
            point_widths,
            nib_follows_tilt: stroke.style.nib_follows_tilt,
        }
    }

    pub(crate) fn tessellate(stroke: &Stroke, points: &[StrokePoint]) -> Vec<RenderPoint> {
        let last = points.len().saturating_sub(1);
        // The pencil's darkness follows the tilt of its render points too: none with the
        // tilt dynamics off.
        let upright = matches!(stroke.tool_type, ToolType::Pencil)
            && !stroke.style.tilt_dynamics_active();
        points
            .iter()
            .enumerate()
            .map(|(index, point)| RenderPoint {
                x: point.x,
                y: point.y,
                pressure: drawn_pressure(stroke, point.pressure),
                width: stroke.style.effective_width_for_point(
                    &stroke.tool_type,
                    point,
                    // As it was written: a turned page turns the ink, not the tilt.
                    neighbour_direction(points, index, last)
                        .map(|direction| direction - stroke.text_rotation.to_radians()),
                ),
                speed: point.speed,
                tilt_x: if upright { 0.0 } else { point.tilt_x },
                tilt_y: if upright { 0.0 } else { point.tilt_y },
                azimuth: point.azimuth,
                altitude: point.altitude,
                twist: point.twist,
            })
            .collect()
    }
}

/// The pencil's darkness follows the pressure of its render points, so they carry
/// what the Pressure setting leaves of it: 1 with the setting off. The other tools
/// ship the pen's own. Mirrors editor-prediction.js `previewRenderPoint`.
fn drawn_pressure(stroke: &Stroke, pressure: f32) -> f32 {
    if !matches!(stroke.tool_type, ToolType::Pencil) {
        return pressure;
    }
    let strength = if stroke.style.pressure_enabled {
        stroke.style.pressure_sensitivity.clamp(0.0, 1.0)
    } else {
        0.0
    };
    1.0 + strength * (pressure - 1.0)
}

/// Heading from the previous to the next point (clamped to the list ends), or
/// `None` when they coincide: a lone point or a still pen has no direction.
fn neighbour_direction(points: &[StrokePoint], index: usize, last: usize) -> Option<f32> {
    let prev = &points[index.saturating_sub(1)];
    let next = &points[(index + 1).min(last)];
    let (dx, dy) = (next.x - prev.x, next.y - prev.y);
    (dx != 0.0 || dy != 0.0).then(|| dy.atan2(dx))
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

    // W8: a cache hit hands out the cached tessellation and path, not copies.
    #[test]
    fn a_cache_hit_shares_the_tessellation_instead_of_copying_it() {
        let stroke = stroke_with(ToolType::Pen, StrokeStyle::pen("#111111", 8.0));
        let first = RenderItem::from_stroke(&stroke, false);
        let second = RenderItem::from_stroke(&stroke, false);
        assert!(std::sync::Arc::ptr_eq(&first.render_points, &second.render_points));
        assert!(std::sync::Arc::ptr_eq(
            first.path_d.as_ref().expect("pen ships a path"),
            second.path_d.as_ref().expect("pen ships a path"),
        ));
    }

    // Sharing must not reach the wire: `Arc<[T]>` / `Arc<str>` serialize exactly
    // like the `Vec` / `String` they replaced, in bincode and in JSON.
    #[test]
    fn shared_fields_serialize_like_the_owned_types_they_replaced() {
        let item = RenderItem::from_stroke(
            &stroke_with(ToolType::Pen, StrokeStyle::pen("#111111", 8.0)),
            false,
        );
        let owned = (
            item.render_points.to_vec(),
            item.path_d.as_deref().map(str::to_owned),
            item.path_joins.as_deref().map(str::to_owned),
        );
        let shared = (
            item.render_points.clone(),
            item.path_d.clone(),
            item.path_joins.clone(),
        );
        assert_eq!(bincode::serialize(&owned).unwrap(), bincode::serialize(&shared).unwrap());
        assert_eq!(serde_json::to_string(&owned).unwrap(), serde_json::to_string(&shared).unwrap());
        let bytes = bincode::serialize(&item).unwrap();
        assert_eq!(bincode::deserialize::<RenderItem>(&bytes).unwrap(), item);
    }

    fn stroke_with(tool: ToolType, style: StrokeStyle) -> Stroke {
        Stroke::new(
            "stroke_1".to_string(),
            "page_1".to_string(),
            tool,
            style,
            vec![
                {
                    let mut point = StrokePoint::new(0.0, 0.0, 1);
                    point.pressure = 0.2;
                    point
                },
                {
                    let mut point = StrokePoint::new(30.0, 4.0, 2);
                    point.pressure = 0.6;
                    point
                },
                {
                    let mut point = StrokePoint::new(60.0, 0.0, 3);
                    point.pressure = 1.0;
                    point
                },
            ],
            1,
        )
    }

    // v2-2a: committed strokes carry engine-built geometry; previews do not, and
    // the host keeps drawing its own wet ink.
    #[test]
    fn only_committed_items_carry_an_ink_path() {
        let stroke = stroke_with(ToolType::Pen, StrokeStyle::pen("#111111", 4.0));

        let committed = RenderItem::from_stroke(&stroke, false);
        let path = committed.path_d.expect("committed pen ships a path");
        assert!(path.starts_with('M'), "got {path}");
        assert!(committed.path_fill, "a variable-width pen ribbon is filled");
        assert!(committed.path_joins.is_some(), "a ribbon ships its join discs");

        let preview = RenderItem::from_stroke(&stroke, true);
        assert!(preview.path_d.is_none());
        assert!(preview.path_joins.is_none());
        assert!(!preview.path_fill);
    }

    // A constant-width stroke is a stroked centreline, not a filled outline, and
    // the host must be told which without consulting the tool name.
    #[test]
    fn highlighter_ships_a_stroked_centreline() {
        let mut style = StrokeStyle::highlighter("#FFF176", 18.0);
        style.pressure_enabled = false;
        let item = RenderItem::from_stroke(&stroke_with(ToolType::Highlighter, style), false);
        assert!(item.path_d.is_some());
        assert!(!item.path_fill);
        assert!(item.path_joins.is_none());
    }

    // v2-2b: pencil appearance is host-rendered (its ribbon under a grain mask),
    // so the engine ships the grain identity rather than a path — and it
    // pins the blend mode, which the host used to special-case by tool name.
    #[test]
    fn pencil_ships_a_footprint_path_and_a_grain_descriptor() {
        // Deliberately a style whose blend was left at the default.
        let style = StrokeStyle::pen("#333333", 3.0);
        assert_eq!(style.blend_mode, BlendMode::Normal);
        let item = RenderItem::from_stroke(&stroke_with(ToolType::Pencil, style), false);

        // Every ink tool ships a path. Pencil's is the footprint — where the
        // graphite is — and `grain_seed` says how to texture it.
        assert!(item.path_fill, "the footprint is a filled ribbon");
        assert!(
            item.path_d.as_deref().is_some_and(|d| d.starts_with('M')),
            "pencil ships its footprint: {:?}",
            item.path_d
        );
        assert_eq!(item.grain_seed.as_deref(), Some("stroke_1"));
        assert_eq!(item.blend_mode, BlendMode::Multiply);

        let pen = RenderItem::from_stroke(
            &stroke_with(ToolType::Pen, StrokeStyle::pen("#111111", 4.0)),
            false,
        );
        assert!(pen.grain_seed.is_none(), "only pencil is grained");
        assert_eq!(pen.blend_mode, BlendMode::Normal);
    }
}
