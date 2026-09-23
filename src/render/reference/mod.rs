//! The reference renderer: the authoritative rasterizer for `RenderItem`.
//!
//! `render::ink_path` says where the ink *is*. This says what it *looks like* —
//! one executable definition of a committed page, so a host can be checked
//! against a picture instead of against a prose description of one. Feature
//! `reference-renderer`, off by default: the engine's job is to hand a host
//! geometry and appearance parameters, not to paint, and the Tauri build must
//! not grow a rasterizer it never calls.
//!
//! It is a port of `frontend/screens/render/render-painters.js` `drawItemSource`
//! — the function the real host's committed-ink bitmap bake and its direct
//! canvas path both go through — branch for branch, in the same order:
//!
//! | branch                  | painted as                                                |
//! |-------------------------|-----------------------------------------------------------|
//! | text layer              | skipped (see "What this does not define")                 |
//! | one render point        | filled disc, radius `base_width / 2`                      |
//! | lasso                   | skipped (marquee, not ink; the host themes it)            |
//! | pencil                  | `PENCIL_FEATHER_LAYERS` ribbon stack, multiplied          |
//! | fountain pen            | `path_d` filled nonzero, near-opaque alpha snapped to 1   |
//! | highlighter             | `path_d` stroked, round caps and joins                    |
//! | pen / ballpoint         | `path_d` + `path_joins` filled nonzero, or stroked        |
//!
//! ## Why compositing is spelled out and not folded
//!
//! A ribbon's quads and its join discs overlap heavily — a disc caps every quad
//! it sits on. Filling them one after another under a shared alpha below 1
//! composites the overlap twice and bands the ribbon at every join. The host
//! avoids that with a scratch layer (canvas) or a `<g opacity>` (SVG); this does
//! the same with a scratch `Pixmap`, in the same places. `fill_composited` vs
//! `fill_direct` below is that distinction, and which one a branch uses is not a
//! free choice — it is what the host does there.
//!
//! ## What this does not define
//!
//! * **Text items.** They need a font, a shaper and a baseline metric, none of
//!   which the engine has or should have.
//! * **The lasso marquee.** Dashed, and coloured from a live CSS custom property
//!   (`--accent-cyan`) that changes with the host's theme. It is chrome, not ink.
//! * **Pencil graphite grain.** The host masks the feather stack with a 1800px
//!   paper-scan PNG (`frontend/assets/pencil_texture.png`), phase-anchored per
//!   stroke from `RenderItem::grain_seed`. That is a raster asset living in the
//!   host, not a filter this side can specify — so the reference draws the
//!   ungrained stack, which is exactly the host's own branch for a tile that has
//!   not decoded yet. Everything the engine owns about pencil — the geometry,
//!   the three feather scales and alphas, the multiply blend, the grain identity
//!   — is defined here; the tile is not.
//!
//! Wet previews are skipped outright: the host owns them by contract, and they
//! carry no `path_d` to be authoritative about.

use tiny_skia::{
    BlendMode as SkiaBlend, Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Stroke, Transform,
};

use crate::render::ink_path::{
    fountain_ribbon_path, points_to_path, stroke_has_width_variation, variable_width_ribbon,
    InkPoint,
};
use crate::render::render_item::RenderItem;
use crate::render::render_layer::RenderLayerKind;
use crate::stroke::stroke_style::BlendMode;
use crate::tool::tool_type::ToolType;

mod color;
mod path;

pub use color::{parse_color, Rgba};
pub use path::parse_path;

/// Rasterize one page of committed ink onto a transparent surface.
///
/// The pixmap is `ceil(page_w * scale)` by `ceil(page_h * scale)`; every item is
/// drawn in page coordinates through a uniform `scale` transform, which is the
/// space `RenderItem` guarantees for `render_points`, `bounding_box`, `path_d`
/// and `path_joins` alike. Preview items are skipped — the host owns wet ink.
///
/// # Panics
///
/// If the page has no representable pixel size, or if an item carries a path
/// outside the grammar `render::ink_path` emits (see [`parse_path`]).
pub fn render_page(items: &[RenderItem], page_w: f32, page_h: f32, scale: f32) -> Pixmap {
    let width = ((page_w * scale).ceil().max(1.0)) as u32;
    let height = ((page_h * scale).ceil().max(1.0)) as u32;
    let mut pixmap = Pixmap::new(width, height)
        .unwrap_or_else(|| panic!("reference renderer: no pixmap for {width}x{height}"));
    let transform = Transform::from_scale(scale, scale);
    for item in items.iter().filter(|item| !item.is_preview) {
        draw_item(&mut pixmap, item, transform);
    }
    pixmap
}

// --- the one item ------------------------------------------------------------

/// `drawItemSource`, in its branch order. The order matters: a single-point item
/// is a dot for every tool, including the ones that would otherwise build a
/// ribbon, and that test comes before the tool test.
fn draw_item(pixmap: &mut Pixmap, item: &RenderItem, transform: Transform) {
    if item.layer == RenderLayerKind::Text {
        return;
    }
    let points: Vec<InkPoint> = item.render_points.iter().map(InkPoint::from).collect();
    if points.is_empty() {
        return;
    }
    let ink = Ink {
        color: parse_color(&item.color),
        opacity: item.opacity,
        blend: blend_of(item),
        width: base_stroke_width(item),
    };

    if points.len() == 1 {
        let mut builder = PathBuilder::new();
        builder.push_circle(points[0].x as f32, points[0].y as f32, (ink.width * 0.5) as f32);
        if let Some(dot) = builder.finish() {
            fill_direct(pixmap, &dot, &ink, ink.opacity, transform);
        }
        return;
    }

    match item.tool_type {
        ToolType::Lasso => (),
        ToolType::Pencil => draw_pencil(pixmap, &points, &ink, transform),
        ToolType::FountainPen => draw_fountain_pen(pixmap, item, &points, &ink, transform),
        ToolType::Highlighter => stroke_centreline(
            pixmap,
            &centreline(item, &points),
            ink.width,
            &ink,
            ink.opacity,
            transform,
        ),
        _ => draw_ballpoint(pixmap, item, &points, &ink, transform),
    }
}

/// Everything a branch needs to paint with, resolved once per item.
struct Ink {
    color: Rgba,
    opacity: f32,
    blend: SkiaBlend,
    /// `render-core.js` `baseStrokeWidth`: the width every centreline branch
    /// strokes with and every ribbon builder is seeded from.
    width: f64,
}

fn blend_of(item: &RenderItem) -> SkiaBlend {
    match item.blend_mode {
        BlendMode::Multiply => SkiaBlend::Multiply,
        BlendMode::Normal => SkiaBlend::SourceOver,
    }
}

/// `render-core.js` `baseStrokeWidth`: `Math.max(0.75, item.width || 1)`. The
/// `|| 1` catches a zero (and a NaN) width, which is why this is not a bare
/// `max`.
fn base_stroke_width(item: &RenderItem) -> f64 {
    let width = item.width as f64;
    let width = if width == 0.0 || width.is_nan() { 1.0 } else { width };
    0.75_f64.max(width)
}

/// The stroked centreline for an item: the engine's when it shipped one (the
/// engine owns ink geometry by contract), rebuilt otherwise — a wet-preview
/// clone or a tool that ships none. `ink_path`'s byte parity gate is what makes
/// those two the same string.
fn centreline(item: &RenderItem, points: &[InkPoint]) -> String {
    match item.path_d.as_deref() {
        Some(d) if !item.path_fill => d.to_string(),
        _ => points_to_path(points),
    }
}

// --- tool branches -----------------------------------------------------------

/// `drawBallpoint` + `drawBallpointVariable`. A filled ribbon when the item says
/// so (or, absent an engine path, when the widths actually vary), else a plain
/// round-capped centreline at full width.
fn draw_ballpoint(
    pixmap: &mut Pixmap,
    item: &RenderItem,
    points: &[InkPoint],
    ink: &Ink,
    transform: Transform,
) {
    let filled = match item.path_d.as_deref() {
        Some(_) => item.path_fill,
        None => stroke_has_width_variation(points),
    };
    if !filled {
        stroke_centreline(
            pixmap,
            &centreline(item, points),
            ink.width,
            ink,
            ink.opacity,
            transform,
        );
        return;
    }

    let ribbon = match item.path_d.as_deref() {
        Some(d) => Some((
            d.to_string(),
            item.path_joins.as_deref().unwrap_or_default().to_string(),
        )),
        None => variable_width_ribbon(points, ink.width, false)
            .map(|ribbon| (ribbon.d, ribbon.joins)),
    };
    let Some((d, joins)) = ribbon else {
        // Too short to form a ribbon: the host falls back to a plain stroke.
        stroke_centreline(
            pixmap,
            &points_to_path(points),
            ink.width,
            ink,
            ink.opacity,
            transform,
        );
        return;
    };

    // The host branches on the ITEM's opacity, not on the effective alpha, so a
    // colour that carries its own alpha double-composites the quad/disc overlap
    // on the direct branch. Reproduced rather than fixed: this is a renderer of
    // record, and the record is what the host draws.
    if ink.opacity < 1.0 {
        fill_composited(pixmap, &[&d, &joins], ink, ink.opacity, transform);
    } else {
        for path in [&d, &joins] {
            if let Some(path) = parse_path(path) {
                fill_direct(pixmap, &path, ink, ink.opacity, transform);
            }
        }
    }
}

/// `drawFountainPen`. One filled nib ribbon, no join discs — and a near-opaque
/// stroke snaps to fully opaque, which is paint the host owns and the engine
/// never encodes in `opacity`.
fn draw_fountain_pen(
    pixmap: &mut Pixmap,
    item: &RenderItem,
    points: &[InkPoint],
    ink: &Ink,
    transform: Transform,
) {
    let alpha = if ink.opacity >= 0.9 { 1.0 } else { ink.opacity };
    let ribbon = match item.path_d.as_deref() {
        Some(d) if item.path_fill => Some(d.to_string()),
        Some(_) => None,
        None => fountain_ribbon_path(points, ink.width),
    };
    match ribbon.as_deref().and_then(parse_path) {
        Some(path) => fill_direct(pixmap, &path, ink, alpha, transform),
        // The fallback runs at the RAW opacity, not the snapped one.
        None => stroke_centreline(
            pixmap,
            &centreline(item, points),
            ink.width,
            ink,
            ink.opacity,
            transform,
        ),
    }
}

/// The three nested ribbons whose alphas accumulate to a stepped ramp across the
/// outer 40% of the half-width, so a pencil stroke dissolves at its edge instead
/// of stopping at a vector boundary (`drawPencilCommitted`, ungrained branch).
///
/// The engine ships no `path_d` for pencil — its look is this stack under a
/// host-owned grain mask — so the geometry is built here from `render_points`,
/// through the same byte-gated builder the host uses.
fn draw_pencil(pixmap: &mut Pixmap, points: &[InkPoint], ink: &Ink, transform: Transform) {
    let ribbon = if stroke_has_width_variation(points) {
        variable_width_ribbon(points, ink.width, true)
    } else {
        None
    };
    let Some(ribbon) = ribbon.filter(|ribbon| !ribbon.feather.is_empty()) else {
        // Constant width (mouse, pressure off): no ribbon to scale, so the same
        // feather comes from nesting the plain stroke at scaled widths.
        for (scale, alpha) in crate::render::ink_path::PENCIL_FEATHER_LAYERS {
            stroke_centreline(
                pixmap,
                &points_to_path(points),
                ink.width * scale,
                ink,
                ink.opacity * alpha as f32,
                transform,
            );
        }
        return;
    };
    for layer in &ribbon.feather {
        // Every layer composites its quads and discs before it fades, the way
        // `<g opacity>` does on the SVG side.
        fill_composited(
            pixmap,
            &[&layer.d, &layer.joins],
            ink,
            ink.opacity * layer.alpha as f32,
            transform,
        );
    }
}

// --- painting primitives -----------------------------------------------------

fn paint_for(ink: &Ink, alpha: f32) -> Paint<'static> {
    let (red, green, blue, color_alpha) = ink.color;
    let mut paint = Paint {
        anti_alias: true,
        blend_mode: ink.blend,
        ..Paint::default()
    };
    // The colour's own alpha multiplies with the item's opacity, because on the
    // host one is a fill style and the other a `globalAlpha` / `opacity`.
    paint.set_color(
        Color::from_rgba(red, green, blue, (color_alpha * alpha).clamp(0.0, 1.0))
            .expect("channels are clamped to 0..=1"),
    );
    paint
}

/// One fill straight onto the page, alpha folded into the colour. Correct
/// wherever the host fills a single path, or fills at `globalAlpha` 1.
fn fill_direct(pixmap: &mut Pixmap, path: &Path, ink: &Ink, alpha: f32, transform: Transform) {
    pixmap.fill_path(path, &paint_for(ink, alpha), FillRule::Winding, transform, None);
}

/// Fill several overlapping paths as ONE shape, then fade the result — the
/// scratch-layer dance `drawBallpointVariable` and `drawPencilCommitted` do.
/// Filling them separately under a shared alpha would darken every overlap twice.
fn fill_composited(
    pixmap: &mut Pixmap,
    paths: &[&str],
    ink: &Ink,
    alpha: f32,
    transform: Transform,
) {
    let parsed: Vec<Path> = paths.iter().filter_map(|d| parse_path(d)).collect();
    if parsed.is_empty() {
        return;
    }
    let Some(mut scratch) = Pixmap::new(pixmap.width(), pixmap.height()) else {
        return;
    };
    // The scratch layer composites internally at full alpha with plain
    // source-over; the item's blend mode belongs to the finished stack.
    let opaque = Ink {
        color: ink.color,
        opacity: 1.0,
        blend: SkiaBlend::SourceOver,
        width: ink.width,
    };
    for path in &parsed {
        fill_direct(&mut scratch, path, &opaque, 1.0, transform);
    }
    pixmap.draw_pixmap(
        0,
        0,
        scratch.as_ref(),
        &PixmapPaint {
            opacity: alpha.clamp(0.0, 1.0),
            blend_mode: ink.blend,
            ..PixmapPaint::default()
        },
        Transform::identity(),
        None,
    );
}

/// `strokePath`: round caps, round joins, and the same 0.35 floor on the line
/// width that keeps a hairline visible.
fn stroke_centreline(
    pixmap: &mut Pixmap,
    d: &str,
    width: f64,
    ink: &Ink,
    alpha: f32,
    transform: Transform,
) {
    let Some(path) = parse_path(d) else {
        return;
    };
    let stroke = Stroke {
        width: 0.35_f64.max(width) as f32,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint_for(ink, alpha), &stroke, transform, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::render_item::RenderPoint;

    fn point(x: f32, y: f32, width: f32) -> RenderPoint {
        RenderPoint {
            x,
            y,
            pressure: 0.5,
            width,
            speed: 0.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
            azimuth: 0.0,
            altitude: 0.0,
            twist: 0.0,
        }
    }

    fn item(tool: ToolType, points: Vec<RenderPoint>) -> RenderItem {
        let path = crate::render::ink_path::build_ink_path(&tool, 4.0, &points);
        RenderItem {
            stroke_id: "stroke_1".to_string(),
            layer: RenderLayerKind::from_tool(&tool, false),
            blend_mode: if tool == ToolType::Pencil {
                BlendMode::Multiply
            } else {
                BlendMode::Normal
            },
            grain_seed: (tool == ToolType::Pencil).then(|| "stroke_1".to_string()),
            text_rotation: 0.0,
            text_bold: false,
            tool_type: tool,
            color: "#1D3F8F".to_string(),
            width: 4.0,
            opacity: 1.0,
            points_start: None,
            render_points: points.into(),
            bounding_box: crate::geometry::Rect::new(0.0, 0.0, 100.0, 40.0),
            is_preview: false,
            audio_time_ms: None,
            audio_session_id: None,
            text: None,
            path_d: path.as_ref().map(|path| path.d.as_str().into()),
            path_joins: path
                .as_ref()
                .filter(|path| !path.joins.is_empty())
                .map(|path| path.joins.as_str().into()),
            path_fill: path.as_ref().is_some_and(|path| path.fill),
        }
    }

    fn swell() -> Vec<RenderPoint> {
        vec![
            point(10.0, 20.0, 1.0),
            point(40.0, 26.0, 3.0),
            point(70.0, 20.0, 6.0),
            point(100.0, 30.0, 2.0),
        ]
    }

    fn inked(pixmap: &Pixmap) -> usize {
        pixmap.pixels().iter().filter(|pixel| pixel.alpha() > 0).count()
    }

    #[test]
    fn every_writing_tool_puts_ink_on_the_page() {
        for tool in [
            ToolType::Pen,
            ToolType::Ballpoint,
            ToolType::FountainPen,
            ToolType::Pencil,
            ToolType::Highlighter,
        ] {
            let pixmap = render_page(&[item(tool.clone(), swell())], 140.0, 60.0, 2.0);
            assert!(inked(&pixmap) > 200, "{tool:?} drew {} px", inked(&pixmap));
        }
    }

    #[test]
    fn the_page_starts_transparent_and_is_sized_by_the_scale() {
        let pixmap = render_page(&[], 140.0, 60.0, 2.0);
        assert_eq!((pixmap.width(), pixmap.height()), (280, 120));
        assert_eq!(inked(&pixmap), 0);
    }

    // Wet ink is the host's by contract, and a preview carries no engine path to
    // be authoritative about.
    #[test]
    fn preview_items_are_skipped() {
        let mut preview = item(ToolType::Pen, swell());
        preview.is_preview = true;
        assert_eq!(inked(&render_page(&[preview], 140.0, 60.0, 2.0)), 0);
    }

    // Text needs a font and the lasso needs the host's live theme colour; both
    // are named as out of scope in the module docs, so neither may quietly draw.
    #[test]
    fn text_and_lasso_items_draw_nothing() {
        let mut text = item(ToolType::Text, swell());
        text.layer = RenderLayerKind::Text;
        text.text = Some("hello".to_string());
        assert_eq!(inked(&render_page(&[text], 140.0, 60.0, 2.0)), 0);

        let lasso = item(ToolType::Lasso, swell());
        assert_eq!(inked(&render_page(&[lasso], 140.0, 60.0, 2.0)), 0);
    }

    #[test]
    fn a_single_point_item_is_a_dot_for_every_tool() {
        for tool in [ToolType::Pen, ToolType::FountainPen, ToolType::Highlighter] {
            let dot = item(tool.clone(), vec![point(50.0, 30.0, 4.0)]);
            let pixmap = render_page(&[dot], 140.0, 60.0, 2.0);
            let painted = inked(&pixmap);
            // A disc of radius 2 at scale 2 covers ~50 px; a stroked centreline
            // of one point would cover none.
            assert!((30..200).contains(&painted), "{tool:?} drew {painted} px");
        }
    }

    // A ribbon's quads and its join discs overlap; fading them separately would
    // darken every overlap twice. The composited path must be strictly lighter
    // than the same geometry drawn opaque, and uniformly so.
    #[test]
    fn a_translucent_ribbon_composites_once() {
        let mut faded = item(ToolType::Pen, swell());
        faded.opacity = 0.5;
        let opaque = item(ToolType::Pen, swell());

        let faded = render_page(&[faded], 140.0, 60.0, 2.0);
        let solid = render_page(&[opaque], 140.0, 60.0, 2.0);
        assert_eq!(inked(&faded), inked(&solid), "same geometry, same coverage");
        // Every covered pixel is at most half as opaque, and none is darker than
        // a second composite would have made it.
        for (faded, solid) in faded.pixels().iter().zip(solid.pixels()) {
            assert!(
                faded.alpha() as u16 <= (solid.alpha() as u16 + 1) / 2 + 1,
                "{} vs {}",
                faded.alpha(),
                solid.alpha()
            );
        }
    }

    // The reference builds pencil's feather stack from POINTS, not from the
    // footprint path the engine now ships — which is what makes this a check
    // rather than a tautology, and why the goldens do not move. It must still be
    // three layers, not one flat fill, or the stroke ends at a hard vector edge.
    #[test]
    fn pencil_is_a_feather_stack_over_the_footprint_the_engine_ships() {
        let pencil = item(ToolType::Pencil, swell());
        let footprint = pencil.path_d.clone().expect("pencil ships its footprint");
        assert!(pencil.path_fill, "the footprint is a filled ribbon");
        let joins = pencil.path_joins.clone();
        let stack = render_page(&[pencil], 140.0, 60.0, 2.0);

        // The outer layer is the widest and the faintest, so the stroke has to
        // show partial coverage well below full alpha somewhere on its edge.
        let alphas: Vec<u8> = stack
            .pixels()
            .iter()
            .map(|pixel| pixel.alpha())
            .filter(|alpha| *alpha > 0)
            .collect();
        assert!(alphas.iter().any(|alpha| *alpha < 120), "no feathered edge");
        assert!(alphas.iter().any(|alpha| *alpha > 200), "no solid core");

        // "Where the ink is": filling the shipped footprint alone covers the
        // same pixels the three-layer stack does. A host that draws the path and
        // textures it from `grain_seed` is therefore inking the right region.
        let mut filled = Pixmap::new(stack.width(), stack.height()).expect("a pixmap");
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(Color::BLACK);
        for path in [Some(&*footprint), joins.as_deref()].into_iter().flatten() {
            if let Some(path) = parse_path(path) {
                filled.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::from_scale(2.0, 2.0),
                    None,
                );
            }
        }
        let (footprint_px, stack_px) = (inked(&filled), inked(&stack));
        let drift = (footprint_px as f64 - stack_px as f64).abs() / stack_px as f64;
        assert!(
            drift <= 0.01,
            "footprint covers {footprint_px}px, the feather stack {stack_px}px ({:.2}%)",
            drift * 100.0
        );
    }

    // Near-opaque fountain ink snaps to fully opaque — paint the host owns and
    // the engine never folds into `opacity`.
    #[test]
    fn a_near_opaque_fountain_stroke_snaps_to_opaque() {
        let mut nearly = item(ToolType::FountainPen, swell());
        nearly.opacity = 0.92;
        let full = item(ToolType::FountainPen, swell());
        assert_eq!(
            render_page(&[nearly], 140.0, 60.0, 2.0).data(),
            render_page(&[full], 140.0, 60.0, 2.0).data()
        );
    }

    // The colour's alpha and the item's opacity both apply; neither wins.
    #[test]
    fn a_colour_alpha_multiplies_with_the_items_opacity() {
        let alpha_of = |color: &str, opacity: f32| {
            let mut item = item(ToolType::Highlighter, swell());
            item.color = color.to_string();
            item.opacity = opacity;
            render_page(&[item], 140.0, 60.0, 2.0)
                .pixels()
                .iter()
                .map(|pixel| pixel.alpha())
                .max()
                .unwrap_or(0)
        };
        let full = alpha_of("#1D3F8F", 1.0);
        assert!(alpha_of("#1D3F8F80", 1.0) < full);
        assert!(alpha_of("#1D3F8F80", 0.5) < alpha_of("#1D3F8F80", 1.0));
    }
}
