//! The stroke width model: per-point width from pressure, tilt and the tool, the
//! bounds pad that covers it, and the tilt orientation it reads. Hot-path pure
//! functions, split out of stroke_style.rs.
use crate::tool::tool_type::ToolType;

use super::stroke_point::StrokePoint;
use super::stroke_style::StrokeStyle;

/// `(azimuth, flat)` of the pen, from `tilt_x`/`tilt_y` (degrees) only: the one
/// representation the native and browser paths fill the same way. `azimuth` is
/// in radians, page coordinates; `flat` is 0 upright .. 1 lying flat.
pub fn tilt_orientation(point: &StrokePoint) -> (f32, f32) {
    let tx = point.tilt_x.to_radians().tan();
    let ty = point.tilt_y.to_radians().tan();
    let altitude = (1.0 / tx.hypot(ty)).atan(); // 1/0 = inf → π/2 upright
    let flat = (1.0 - altitude / std::f32::consts::FRAC_PI_2).clamp(0.0, 1.0);
    (ty.atan2(tx), flat)
}

/// `flat` where pencil shading starts and where it is full. Measured on device:
/// writing reads flat 0.21-0.43 (2026-12-23), the pen laid down to shade
/// 0.51-0.59 (2026-10-07), so shading is well on its way there and starts where
/// writing ends. The stored tilt is averaged (stroke_smoothing.rs), which
/// keeps small changes of grip from flicking it on and off.
/// ponytail: tuned to one hand; per-user setting if another writer's
/// handwriting starts shading or their shading never peaks.
const SHADE_START: f32 = 0.42;
const SHADE_FULL: f32 = 0.56;
/// Pencil width at full shade is its tilt-free width × (1 + this), and the width
/// cap (× base) leaves room for it.
const PENCIL_SHADE_WIDEN: f32 = 2.0;
const PENCIL_SHADE_MAX_RATIO: f32 = 3.8;
/// The same for ink without `StrokeStyle::nib_follows_tilt`, which keeps its look.
const SAVED_PENCIL_SHADE_WIDEN: f32 = 1.6;
const SAVED_PENCIL_SHADE_MAX_RATIO: f32 = 3.2;
pub(crate) const SAVED_PENCIL_SHADE_FADE: f32 = 0.2;
/// Below a writing grip the pencil stands on its point: from `flat` POINT_END up
/// to upright (POINT_FULL) its line narrows by POINT_NARROW.
const POINT_FULL: f32 = 0.08;
const POINT_END: f32 = 0.3;
const PENCIL_POINT_NARROW: f32 = 0.35;
/// How far the fountain pen widens with the lean of the pen (at 90 degrees).
const FOUNTAIN_TILT_BOOST: f32 = 0.6;
/// Laid down past the writing grip, the fountain pen lays a broader line, as the
/// pencil does: × (1 + this) at full shade, with a cap (× base) that has room.
const FOUNTAIN_SHADE_WIDEN: f32 = 0.8;
const FOUNTAIN_SHADE_MAX_RATIO: f32 = 2.4;
/// The nib effect starts at the first `flat` (below it the azimuth is noise) and is
/// full from the second, so tipping the pen up fades it out instead of cutting it.
const NIB_START: f32 = 0.05;
const NIB_FULL: f32 = 0.25;
/// Fountain pen width cap (× base).
const FOUNTAIN_MAX_RATIO: f32 = 1.72;
/// How much a fully shaded pencil stroke lightens, and how much a writing grip
/// does against the upright point.
// ponytail: one opacity per stroke (the mean over its points), so laying the pencil
// down mid-stroke re-tints the part already drawn; opacity per point needs the
// pencil drawn in pieces.
pub(crate) const PENCIL_GRIP_FADE: f32 = 0.12;
pub(crate) const PENCIL_SHADE_FADE: f32 = 0.55;

/// 0 up to a writing grip, 1 with the pen laid down (smoothstep between).
pub fn shade_amount(flat: f32) -> f32 {
    smoothstep(flat, SHADE_START, SHADE_FULL)
}

/// 1 with the pen upright, 0 from an ordinary writing grip on. `None` at 0/0: a
/// mouse, a finger and a pen without tilt report that, not an upright pencil.
pub(crate) fn point_amount(point: &StrokePoint) -> Option<f32> {
    let reported = point.tilt_x != 0.0 || point.tilt_y != 0.0;
    reported.then(|| 1.0 - smoothstep(tilt_orientation(point).1, POINT_FULL, POINT_END))
}

fn smoothstep(value: f32, from: f32, to: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl StrokeStyle {
    /// Tilt dynamics apply only with tilt itself on.
    pub fn tilt_dynamics_active(&self) -> bool {
        self.tilt_enabled && self.tilt_dynamics
    }

    /// How far a stroke's point bounds are inflated. Exactly `width × 0.8` with
    /// dynamics off (the historical pad, byte-identical bounds). With dynamics
    /// on, the pad covers the widest possible point: half the tool's
    /// sensitivity-scaled max ratio.
    pub fn bounds_pad(&self, tool_type: &ToolType) -> f32 {
        if !self.tilt_dynamics_active() {
            return self.width * 0.8;
        }
        let max_ratio = match tool_type {
            ToolType::Pencil if self.nib_follows_tilt => PENCIL_SHADE_MAX_RATIO,
            ToolType::Pencil => SAVED_PENCIL_SHADE_MAX_RATIO,
            ToolType::FountainPen => FOUNTAIN_SHADE_MAX_RATIO,
            _ => return self.width * 0.8,
        };
        let high = 1.0 + self.pressure_sensitivity.clamp(0.0, 3.0) * (max_ratio - 1.0);
        self.width * (high / 2.0).max(0.8)
    }

    /// `direction` is the stroke's local heading in radians (page coordinates),
    /// or `None` without neighbours; only the fountain's nib factor reads it.
    pub fn effective_width_for_point(
        &self,
        tool_type: &ToolType,
        point: &StrokePoint,
        direction: Option<f32>,
    ) -> f32 {
        // Pressure and tilt are independent: with pressure off, only tilt moves
        // the width, and only on the two tools whose width reads tilt — every
        // other pressure-off tool stays exactly constant.
        let tilt_shapes_width =
            self.tilt_enabled && matches!(tool_type, ToolType::Pencil | ToolType::FountainPen);
        if !self.pressure_enabled && !tilt_shapes_width {
            return self.width.max(0.1);
        }

        let pressure = point.pressure.clamp(0.05, 1.0);
        // Pressure off: the pressure curve (and the speed thinning that rides
        // with it) is neutral 1.0, not the curve evaluated at full pressure —
        // that was 1.38x base on the fountain.
        let curve = |floor, range, gamma| {
            if self.pressure_enabled {
                pressure_curve(pressure, floor, range, gamma)
            } else {
                1.0
            }
        };
        let speed_norm = if self.pressure_enabled {
            (point.speed.max(0.0) / 1800.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tilt = if self.tilt_enabled {
            ((point.tilt_x * point.tilt_x + point.tilt_y * point.tilt_y).sqrt() / 90.0)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dynamics = self.tilt_dynamics_active();

        // Per-tool: the pressure/tilt/speed width factor and the min/max factor
        // bounds (as multiples of the base width).
        let (mut factor, min_ratio, mut max_ratio) = match tool_type {
            ToolType::Ballpoint => {
                let pressure_factor = curve(0.68, 0.40, 0.72);
                (pressure_factor * (1.0 - speed_norm * 0.025), 0.58, 1.14)
            }
            ToolType::Pen => {
                let pressure_factor = curve(0.78, 0.30, 0.78);
                (pressure_factor * (1.0 - speed_norm * 0.03), 0.62, 1.18)
            }
            ToolType::FountainPen => {
                let pressure_factor = curve(0.26, 1.12, 0.70);
                (
                    pressure_factor * (1.0 + tilt * FOUNTAIN_TILT_BOOST) * (1.0 - speed_norm * 0.12),
                    0.24,
                    FOUNTAIN_MAX_RATIO,
                )
            }
            ToolType::Pencil => {
                let pressure_factor = curve(0.48, 0.52, 0.64);
                (
                    pressure_factor * (1.0 + tilt * 0.22) * (1.0 - speed_norm * 0.04),
                    0.42,
                    1.34,
                )
            }
            ToolType::Highlighter => (1.0, 1.0, 1.0),
            _ => (curve(0.62, 0.42, 0.72), 0.45, 1.45),
        };

        // The pencil's point, whatever the pressure strength: applied last.
        let mut narrow = 1.0;
        // Dynamics multiply on top of the magnitude boost above. Off, nothing
        // here runs, so the result is bit-identical to the pre-D curve.
        if dynamics {
            let (azimuth, flat) = tilt_orientation(point);
            match tool_type {
                // Side of the lead: wider, with room to widen.
                ToolType::Pencil if !self.nib_follows_tilt => {
                    factor *= 1.0 + SAVED_PENCIL_SHADE_WIDEN * shade_amount(flat);
                    max_ratio = SAVED_PENCIL_SHADE_MAX_RATIO;
                }
                ToolType::Pencil => {
                    factor *= 1.0 + PENCIL_SHADE_WIDEN * shade_amount(flat);
                    narrow = 1.0 - PENCIL_POINT_NARROW * point_amount(point).unwrap_or(0.0);
                    max_ratio = PENCIL_SHADE_MAX_RATIO;
                }
                // Nib angle: widest when the stroke runs across the azimuth.
                ToolType::FountainPen => {
                    factor *= 1.0 + FOUNTAIN_SHADE_WIDEN * shade_amount(flat);
                    max_ratio = FOUNTAIN_SHADE_MAX_RATIO;
                    // A nib that turns with the lean draws this itself.
                    if let Some(direction) = direction.filter(|_| !self.nib_follows_tilt) {
                        let amount = ((flat - NIB_START) / (NIB_FULL - NIB_START)).clamp(0.0, 1.0);
                        let nib = 0.55 + 0.7 * (direction - azimuth).sin().abs();
                        factor *= 1.0 + (nib - 1.0) * amount;
                    }
                }
                _ => {}
            }
        }

        // Scale the deviation from base width by the global sensitivity. sens=1.0
        // reproduces the tuned curve exactly (identity); 0.0 collapses to constant
        // width; >1.0 exaggerates. The min/max bounds scale the same way so a
        // higher sensitivity can actually reach the wider range.
        let sensitivity = self.pressure_sensitivity.clamp(0.0, 3.0);
        let adjusted = 1.0 + sensitivity * (factor - 1.0);
        let low = 1.0 + sensitivity * (min_ratio - 1.0);
        let high = 1.0 + sensitivity * (max_ratio - 1.0);
        // Floors for a light touch; a pen thinner than 1 has them in proportion.
        let thin = self.width.min(1.0);
        let min_width = (self.width * low).max(0.25 * thin);
        let max_width = (self.width * high).max(0.35 * thin);
        let width = (self.width * adjusted).clamp(min_width, max_width.max(min_width));
        if narrow < 1.0 {
            (width * narrow).max(0.25 * thin)
        } else {
            width
        }
    }
}

/// `pressure` arrives already clamped to `[0.05, 1.0]`.
fn pressure_curve(pressure: f32, floor: f32, range: f32, gamma: f32) -> f32 {
    floor + pressure.powf(gamma) * range
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::tool::tool_type::ToolType;

    fn pen_point(pressure: f32) -> StrokePoint {
        let mut point = StrokePoint::new(0.0, 0.0, 0);
        point.pressure = pressure;
        point
    }

    fn pen_style(sensitivity: f32) -> StrokeStyle {
        let mut style = StrokeStyle::pen("#000000", 4.0);
        style.pressure_sensitivity = sensitivity;
        style
    }

    #[test]
    fn sensitivity_one_matches_the_tuned_curve() {
        // Pen at full pressure: 0.78 + 1^0.78 * 0.30 = 1.08 → 4.0 * 1.08 = 4.32.
        let width = pen_style(1.0).effective_width_for_point(&ToolType::Pen, &pen_point(1.0), None);
        assert!((width - 4.32).abs() < 1e-3, "got {width}");
    }

    #[test]
    fn zero_sensitivity_is_constant_width() {
        let style = pen_style(0.0);
        let light = style.effective_width_for_point(&ToolType::Pen, &pen_point(0.05), None);
        let heavy = style.effective_width_for_point(&ToolType::Pen, &pen_point(1.0), None);
        assert!((light - 4.0).abs() < 1e-3, "light {light}");
        assert!((heavy - 4.0).abs() < 1e-3, "heavy {heavy}");
    }

    #[test]
    fn higher_sensitivity_widens_the_pressure_response() {
        let point = pen_point(1.0);
        let base = pen_style(1.0).effective_width_for_point(&ToolType::Pen, &point, None);
        let strong = pen_style(2.0).effective_width_for_point(&ToolType::Pen, &point, None);
        assert!(strong > base, "strong {strong} vs base {base}");
    }

    fn tilted(pressure: f32, tilt_x: f32, tilt_y: f32) -> StrokePoint {
        let mut point = pen_point(pressure);
        point.tilt_x = tilt_x;
        point.tilt_y = tilt_y;
        point
    }

    fn dynamic(tool: &ToolType, on: bool) -> StrokeStyle {
        let mut style = match tool {
            ToolType::Pencil => crate::engine::writing_engine::WritingEngine::default_style_for_tool(&ToolType::Pencil),
            _ => crate::engine::writing_engine::WritingEngine::default_style_for_tool(&ToolType::FountainPen),
        };
        style.tilt_dynamics = on;
        style
    }

    #[test]
    fn dynamics_off_ignores_direction_bit_for_bit() {
        // Off (the default), or on without tilt_enabled: a direction changes nothing.
        let tools = [
            ToolType::Pen,
            ToolType::Ballpoint,
            ToolType::FountainPen,
            ToolType::Pencil,
            ToolType::Highlighter,
            ToolType::Shape,
        ];
        let mut seed = 0x2545_f491_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        for tool in &tools {
            for tilt_enabled in [true, false] {
                let mut style = dynamic(tool, !tilt_enabled);
                style.tilt_enabled = tilt_enabled;
                for _ in 0..200 {
                    let mut point = tilted(next(), next() * 180.0 - 90.0, next() * 180.0 - 90.0);
                    point.speed = next() * 3000.0;
                    let direction = next() * 6.3 - 3.15;
                    let with = style.effective_width_for_point(tool, &point, Some(direction));
                    let without = style.effective_width_for_point(tool, &point, None);
                    assert_eq!(with.to_bits(), without.to_bits(), "{tool:?} {point:?}");
                }
            }
        }
    }

    #[test]
    fn upright_pen_gives_factor_one() {
        for tool in [ToolType::Pencil, ToolType::FountainPen] {
            let point = tilted(0.5, 0.0, 0.0);
            let off = dynamic(&tool, false).effective_width_for_point(&tool, &point, Some(1.0));
            let on = dynamic(&tool, true).effective_width_for_point(&tool, &point, Some(1.0));
            assert_eq!(on.to_bits(), off.to_bits(), "{tool:?}");
        }
        // Nearly upright (flat < 0.05): no reliable azimuth, so the nib factor is 1.
        let point = tilted(0.5, 2.0, 1.0);
        assert!(tilt_orientation(&point).1 < 0.05);
        let tool = ToolType::FountainPen;
        let off = dynamic(&tool, false).effective_width_for_point(&tool, &point, Some(1.0));
        let on = dynamic(&tool, true).effective_width_for_point(&tool, &point, Some(1.0));
        assert_eq!(on.to_bits(), off.to_bits());
    }

    #[test]
    fn tilt_orientation_reads_azimuth_and_flatness() {
        let (azimuth, flat) = tilt_orientation(&tilted(0.5, 0.0, 0.0));
        assert_eq!((azimuth, flat), (0.0, 0.0));
        let (azimuth, flat) = tilt_orientation(&tilted(0.5, 60.0, 0.0));
        assert!(
            azimuth.abs() < 1e-6 && (flat - 2.0 / 3.0).abs() < 1e-4,
            "{azimuth} {flat}"
        );
        let (azimuth, _) = tilt_orientation(&tilted(0.5, 0.0, 45.0));
        assert!((azimuth - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn pencil_side_is_wider_than_the_tip() {
        let tool = ToolType::Pencil;
        let style = dynamic(&tool, true);
        let upright = style.effective_width_for_point(&tool, &tilted(0.5, 0.0, 0.0), None);
        let flat = style.effective_width_for_point(&tool, &tilted(0.5, 60.0, 0.0), None);
        let flat_off =
            dynamic(&tool, false).effective_width_for_point(&tool, &tilted(0.5, 60.0, 0.0), None);
        assert!(
            flat > upright && flat > flat_off,
            "{upright} {flat} {flat_off}"
        );
        // Past the old 1.34 cap: the side of the lead needs the wider range.
        assert!(flat > style.width * 1.34, "{flat}");
    }

    #[test]
    fn pressure_off_still_shades_by_tilt_and_nothing_else() {
        let pressure_off = |tool: &ToolType| {
            let mut style = dynamic(tool, true);
            style.pressure_enabled = false;
            style.nib_follows_tilt = true;
            style
        };
        // Pencil: press strength and speed are ignored, tilt is not.
        let tool = ToolType::Pencil;
        let style = pressure_off(&tool);
        let width = |pressure: f32, tilt: f32, speed: f32| {
            let mut point = tilted(pressure, tilt, tilt);
            point.speed = speed;
            style.effective_width_for_point(&tool, &point, None)
        };
        assert_eq!(width(0.1, 0.0, 0.0), style.width, "upright = exactly base");
        assert_eq!(width(0.1, 40.0, 0.0).to_bits(), width(0.9, 40.0, 2000.0).to_bits());
        // 3.4035× base: the same number editor-prediction.selfcheck.cjs pins for
        // the wet-preview mirror, so the two cannot drift apart.
        let ratio = width(0.5, 40.0, 0.0) / style.width;
        assert!((ratio - 3.4035).abs() < 1e-3, "{ratio}");
        // Fountain upright: the neutral 1.0, not the full-pressure 1.38x.
        let tool = ToolType::FountainPen;
        let upright = pressure_off(&tool).effective_width_for_point(&tool, &tilted(0.2, 0.0, 0.0), None);
        assert_eq!(upright, pressure_off(&tool).width);
        // Tools whose width never reads tilt stay exactly constant.
        for tool in [ToolType::Ballpoint, ToolType::Pen, ToolType::Highlighter, ToolType::Eraser] {
            let mut style = pressure_off(&tool);
            style.width = 7.0;
            let mut point = tilted(0.3, 50.0, 30.0);
            point.speed = 2500.0;
            assert_eq!(style.effective_width_for_point(&tool, &point, Some(1.0)), 7.0, "{tool:?}");
        }
    }

    #[test]
    fn writing_grip_does_not_shade_but_laying_the_pencil_down_does() {
        use crate::stroke::stroke::Stroke;
        let tool = ToolType::Pencil;
        let new_ink = |on: bool| StrokeStyle { nib_follows_tilt: on, ..dynamic(&tool, on) };
        let stroke = |tilt: f32, on: bool| {
            let points = (0..4).map(|_| tilted(0.5, tilt, tilt)).collect();
            Stroke::new("s".into(), "p".into(), tool.clone(), new_ink(on), points, 0)
        };
        let width = |s: &Stroke| s.style.effective_width_for_point(&tool, &s.points[0], None);
        // The device-measured writing grip (24°/13°): the width of dynamics off, and
        // the ordinary grey between the dark point and the pale side.
        let grip = |on: bool| {
            let points = (0..4).map(|_| tilted(0.5, 24.0, 13.0)).collect();
            Stroke::new("s".into(), "p".into(), tool.clone(), new_ink(on), points, 0)
        };
        let (on, off) = (grip(true), grip(false));
        assert!(tilt_orientation(&on.points[0]).1 < SHADE_START);
        assert!((width(&on) / width(&off) - 1.0).abs() < 0.01, "{} {}", width(&on), width(&off));
        assert!((on.effective_opacity() / off.effective_opacity() - 0.88).abs() < 0.01);
        // Stood up: thin and dark. A mouse has no tilt to read either way.
        let point = stroke(3.0, true);
        assert!(width(&point) < width(&on) * 0.7, "{} {}", width(&point), width(&on));
        assert!(point.effective_opacity() > on.effective_opacity() * 1.1);
        let mouse = |on| stroke(0.0, on);
        assert_eq!(width(&mouse(true)), width(&mouse(false)));
        assert_eq!(mouse(true).effective_opacity(), mouse(false).effective_opacity());
        // Laid down the way the same hand shades (40°/40°): clearly wider and lighter.
        let shading = stroke(40.0, true);
        assert!(width(&shading) > width(&on) * 2.5, "{} {}", width(&shading), width(&on));
        assert!(shading.effective_opacity() < on.effective_opacity() * 0.6);
    }

    #[test]
    fn pencil_alpha_drops_with_flatness() {
        use crate::stroke::stroke::Stroke;
        let alpha = |tilt: f32, on: bool| {
            let points = (0..4).map(|_| tilted(0.5, tilt, 0.0)).collect();
            let style = StrokeStyle { nib_follows_tilt: on, ..dynamic(&ToolType::Pencil, on) };
            Stroke::new("s".into(), "p".into(), ToolType::Pencil, style, points, 0)
                .effective_opacity()
        };
        let opacity = dynamic(&ToolType::Pencil, true).opacity;
        assert_eq!(alpha(0.0, true), opacity);
        assert_eq!(alpha(60.0, false), opacity);
        assert!(
            (alpha(60.0, true) - opacity * (1.0 - PENCIL_SHADE_FADE) * (1.0 - PENCIL_GRIP_FADE)).abs() < 1e-4
        );
        assert!(alpha(60.0, true) < alpha(40.0, true));
        assert!(alpha(40.0, true) < opacity);
        // Only the pencil fades.
        let fountain = Stroke::new(
            "s".into(),
            "p".into(),
            ToolType::FountainPen,
            dynamic(&ToolType::FountainPen, true),
            vec![tilted(0.5, 60.0, 0.0)],
            0,
        );
        assert_eq!(fountain.effective_opacity(), fountain.style.opacity);
    }

    #[test]
    fn fountain_across_the_nib_is_wider_than_along_it() {
        let tool = ToolType::FountainPen;
        let style = dynamic(&tool, true);
        let point = tilted(0.5, 30.0, 0.0); // azimuth 0, a writing grip
        let along = style.effective_width_for_point(&tool, &point, Some(0.0));
        let across =
            style.effective_width_for_point(&tool, &point, Some(std::f32::consts::FRAC_PI_2));
        let lone = style.effective_width_for_point(&tool, &point, None);
        let off = dynamic(&tool, false).effective_width_for_point(&tool, &point, Some(0.0));
        assert!(across > along, "{across} {along}");
        assert_eq!(lone.to_bits(), off.to_bits(), "no direction: factor 1");
    }

    #[test]
    fn dynamic_widths_stay_within_the_clamps() {
        for (tool, low, high) in [
            (ToolType::FountainPen, 0.24, FOUNTAIN_SHADE_MAX_RATIO),
            (ToolType::Pencil, 0.42, PENCIL_SHADE_MAX_RATIO),
        ] {
            let style = dynamic(&tool, true);
            for pressure in [0.05, 0.5, 1.0] {
                for tilt in [0.0, 30.0, 60.0, 89.0] {
                    for direction in [0.0, 0.7, std::f32::consts::FRAC_PI_2] {
                        let point = tilted(pressure, tilt, tilt / 3.0);
                        let width = style.effective_width_for_point(&tool, &point, Some(direction));
                        assert!(
                            width >= style.width * low - 1e-4 && width <= style.width * high + 1e-4,
                            "{tool:?} p={pressure} t={tilt} d={direction}: {width}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn flat_pencil_bounds_contain_every_ribbon_edge() {
        use crate::render::render_item::RenderItem;
        use crate::stroke::stroke::Stroke;
        // Full pressure, pen lying nearly flat: widths push against the cap.
        let points = (0..8)
            .map(|i| {
                let mut point = tilted(1.0, 85.0, 0.0);
                point.x = 10.0 * i as f32;
                point
            })
            .collect();
        let style = dynamic(&ToolType::Pencil, true);
        assert_eq!(
            dynamic(&ToolType::Pencil, false).bounds_pad(&ToolType::Pencil),
            style.width * 0.8
        );
        let stroke = Stroke::new("s".into(), "p".into(), ToolType::Pencil, style, points, 0);
        let bounds = stroke.bounding_box;
        let item = RenderItem::from_stroke(&stroke, false);
        for point in item.render_points.iter() {
            let half = point.width / 2.0;
            assert!(
                point.width > stroke.style.width * 1.6,
                "must be wide: {}",
                point.width
            );
            assert!(
                point.x - half >= bounds.x
                    && point.y - half >= bounds.y
                    && point.x + half <= bounds.x + bounds.width
                    && point.y + half <= bounds.y + bounds.height,
                "{point:?} outside {bounds:?}"
            );
        }
    }
}
