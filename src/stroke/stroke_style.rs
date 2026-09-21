use serde::{Deserialize, Serialize};

use crate::tool::tool_type::ToolType;

use super::stroke_point::StrokePoint;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub color: String,
    pub width: f32,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub is_highlighter: bool,
    pub pressure_enabled: bool,
    pub tilt_enabled: bool,
    pub smoothing_level: f32,
    /// Global pressure→width sensitivity. 1.0 = the tuned per-tool curve (the
    /// historical behavior), 0.0 = flat/constant width, >1.0 = exaggerated
    /// thick/thin. serde-defaults to 1.0 so strokes saved before this field
    /// deserialize unchanged.
    #[serde(default = "default_pressure_sensitivity")]
    pub pressure_sensitivity: f32,
    /// Workstream D: pencil side shading and fountain nib direction. Effective
    /// only together with `tilt_enabled`. serde-defaults to false, so older
    /// strokes (and every default tool) render exactly as before.
    #[serde(default)]
    pub tilt_dynamics: bool,
}

fn default_pressure_sensitivity() -> f32 {
    1.0
}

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

impl Default for StrokeStyle {
    fn default() -> Self {
        Self::pen("#000000", 4.0)
    }
}

impl StrokeStyle {
    pub fn pen(color: impl Into<String>, width: f32) -> Self {
        Self {
            color: color.into(),
            width,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            is_highlighter: false,
            pressure_enabled: true,
            tilt_enabled: false,
            smoothing_level: 0.08,
            pressure_sensitivity: 1.0,
            tilt_dynamics: false,
        }
    }

    pub fn highlighter(color: impl Into<String>, width: f32) -> Self {
        Self {
            color: color.into(),
            width,
            opacity: 0.45,
            blend_mode: BlendMode::Multiply,
            is_highlighter: true,
            pressure_enabled: false,
            tilt_enabled: false,
            smoothing_level: 0.12,
            pressure_sensitivity: 1.0,
            tilt_dynamics: false,
        }
    }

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
            ToolType::Pencil => 2.2,
            ToolType::FountainPen => 1.72,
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
        if !self.pressure_enabled && !self.tilt_enabled {
            return self.width.max(0.1);
        }

        let pressure = if self.pressure_enabled {
            point.pressure.clamp(0.05, 1.0)
        } else {
            1.0
        };
        let speed = point.speed.max(0.0);
        let speed_norm = (speed / 1800.0).clamp(0.0, 1.0);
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
                let pressure_factor = pressure_curve(pressure, 0.68, 0.40, 0.72);
                (pressure_factor * (1.0 - speed_norm * 0.025), 0.58, 1.14)
            }
            ToolType::Pen => {
                let pressure_factor = pressure_curve(pressure, 0.78, 0.30, 0.78);
                (pressure_factor * (1.0 - speed_norm * 0.03), 0.62, 1.18)
            }
            ToolType::FountainPen => {
                let pressure_factor = pressure_curve(pressure, 0.26, 1.12, 0.70);
                (
                    pressure_factor * (1.0 + tilt * 0.38) * (1.0 - speed_norm * 0.12),
                    0.24,
                    1.72,
                )
            }
            ToolType::Pencil => {
                let pressure_factor = pressure_curve(pressure, 0.48, 0.52, 0.64);
                (
                    pressure_factor * (1.0 + tilt * 0.22) * (1.0 - speed_norm * 0.04),
                    0.42,
                    1.34,
                )
            }
            ToolType::Highlighter => (1.0, 1.0, 1.0),
            _ => (pressure_curve(pressure, 0.62, 0.42, 0.72), 0.45, 1.45),
        };

        // Dynamics multiply on top of the magnitude boost above. Off, nothing
        // here runs, so the result is bit-identical to the pre-D curve.
        if dynamics {
            let (azimuth, flat) = tilt_orientation(point);
            match tool_type {
                // Side of the lead: wider, with room to widen.
                ToolType::Pencil => {
                    factor *= 1.0 + 0.8 * flat;
                    max_ratio = 2.2;
                }
                // Nib angle: widest when the stroke runs across the azimuth.
                ToolType::FountainPen if flat >= 0.05 => {
                    if let Some(direction) = direction {
                        factor *= 0.55 + 0.7 * (direction - azimuth).sin().abs();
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
        let min_width = (self.width * low).max(0.25);
        let max_width = (self.width * high).max(0.35);
        (self.width * adjusted).clamp(min_width, max_width.max(min_width))
    }
}

fn pressure_curve(pressure: f32, floor: f32, range: f32, gamma: f32) -> f32 {
    floor + pressure.clamp(0.05, 1.0).powf(gamma) * range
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

    #[test]
    fn missing_sensitivity_field_defaults_to_one() {
        // A style serialized before pressure_sensitivity existed must round-trip to 1.0.
        let json = r##"{"color":"#000000","width":4.0,"opacity":1.0,"blend_mode":"normal","is_highlighter":false,"pressure_enabled":true,"tilt_enabled":false,"smoothing_level":0.08}"##;
        let style: StrokeStyle = serde_json::from_str(json).unwrap();
        assert_eq!(style.pressure_sensitivity, 1.0);
    }

    fn tilted(pressure: f32, tilt_x: f32, tilt_y: f32) -> StrokePoint {
        let mut point = pen_point(pressure);
        point.tilt_x = tilt_x;
        point.tilt_y = tilt_y;
        point
    }

    fn dynamic(tool: &ToolType, on: bool) -> StrokeStyle {
        let mut style = match tool {
            ToolType::Pencil => crate::tool::pencil_tool::default_style(),
            _ => crate::tool::fountain_pen_tool::default_style(),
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
        // Past the old 1.34 cap: the side of the lead needs the 2.2 range.
        assert!(flat > style.width * 1.34, "{flat}");
    }

    #[test]
    fn pencil_alpha_drops_with_flatness() {
        use crate::stroke::stroke::Stroke;
        let alpha = |tilt: f32, on: bool| {
            let points = (0..4).map(|_| tilted(0.5, tilt, 0.0)).collect();
            let style = dynamic(&ToolType::Pencil, on);
            Stroke::new("s".into(), "p".into(), ToolType::Pencil, style, points, 0)
                .effective_opacity()
        };
        let opacity = dynamic(&ToolType::Pencil, true).opacity;
        assert_eq!(alpha(0.0, true), opacity);
        assert_eq!(alpha(60.0, false), opacity);
        assert!((alpha(60.0, true) - opacity * (1.0 - 0.45 * 2.0 / 3.0)).abs() < 1e-4);
        assert!(alpha(80.0, true) < alpha(60.0, true));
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
        let point = tilted(0.5, 45.0, 0.0); // azimuth 0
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
            (ToolType::FountainPen, 0.24, 1.72),
            (ToolType::Pencil, 0.42, 2.2),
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
        // Full pressure, pen lying nearly flat: widths push against the 2.2 cap.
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
        for point in &item.render_points {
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

    #[test]
    fn missing_tilt_dynamics_field_defaults_to_false() {
        let json = r##"{"color":"#000000","width":4.0,"opacity":1.0,"blend_mode":"normal","is_highlighter":false,"pressure_enabled":true,"tilt_enabled":true,"smoothing_level":0.08}"##;
        let style: StrokeStyle = serde_json::from_str(json).unwrap();
        assert!(!style.tilt_dynamics);
    }
}
