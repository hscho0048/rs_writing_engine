//! The engine's ink geometry (`render::ink_path`, the same strings the app draws)
//! as PDF path operators, so exported ink keeps its pressure width, taper and
//! curves instead of a constant-width polyline.
//!
//! Only the subset the ink builders emit is understood: absolute `M`, `L`, `Q`,
//! `A` and `Z`. `A` is only ever half of a join/cap disc (a semicircle whose
//! endpoints are a diameter apart), so it is drawn as two quarter-circle cubics
//! around the chord's midpoint.

use super::pdf_writer::{page_point_to_pdf, pdf_number};

/// Cubic control-point distance for a quarter circle of radius 1.
const QUARTER_ARC_KAPPA: f32 = 0.552_284_7;

/// Appends `d` (page coordinates, y down) as PDF path construction operators.
/// Returns false, with nothing appended, if `d` has anything outside the subset.
///
/// Every semicircle runs with its angle INCREASING in page coordinates — the
/// same orientation the ribbon builders give every quad — so a disc and the
/// quads it caps add up under the nonzero rule instead of cancelling. That lets
/// a ribbon and its joins be one filled path, which also keeps a translucent
/// stroke from darkening where they overlap.
pub(super) fn append_svg_path(content: &mut String, d: &str, page_height: f32) -> bool {
    let mut out = String::new();
    let mut tokens = Tokens::new(d);
    let mut current = (0.0_f32, 0.0_f32);
    let mut start = (0.0_f32, 0.0_f32);
    let point = |out: &mut String, (x, y): (f32, f32)| {
        let (x, y) = page_point_to_pdf(x, y, page_height);
        out.push_str(&pdf_number(x));
        out.push(' ');
        out.push_str(&pdf_number(y));
        out.push(' ');
    };
    while let Some(command) = tokens.command() {
        match command {
            'M' | 'L' => {
                let Some(target) = tokens.pair() else {
                    return false;
                };
                point(&mut out, target);
                out.push_str(if command == 'M' { "m\n" } else { "l\n" });
                if command == 'M' {
                    start = target;
                }
                current = target;
            }
            'Q' => {
                let (Some(control), Some(target)) = (tokens.pair(), tokens.pair()) else {
                    return false;
                };
                // Degree elevation: the cubic through the same curve.
                let c1 = (
                    current.0 + (control.0 - current.0) * 2.0 / 3.0,
                    current.1 + (control.1 - current.1) * 2.0 / 3.0,
                );
                let c2 = (
                    target.0 + (control.0 - target.0) * 2.0 / 3.0,
                    target.1 + (control.1 - target.1) * 2.0 / 3.0,
                );
                point(&mut out, c1);
                point(&mut out, c2);
                point(&mut out, target);
                out.push_str("c\n");
                current = target;
            }
            'A' => {
                // rx ry rotation large-arc sweep x y — only the endpoint matters.
                let (Some(_radii), Some(_rotation), Some(_large), Some(_sweep), Some(target)) = (
                    tokens.pair(),
                    tokens.number(),
                    tokens.number(),
                    tokens.number(),
                    tokens.pair(),
                ) else {
                    return false;
                };
                let center = ((current.0 + target.0) / 2.0, (current.1 + target.1) / 2.0);
                let radius =
                    ((current.0 - center.0).powi(2) + (current.1 - center.1).powi(2)).sqrt();
                let mut angle = (current.1 - center.1).atan2(current.0 - center.0);
                for _ in 0..2 {
                    let next = angle + std::f32::consts::FRAC_PI_2;
                    let at = |a: f32| (center.0 + radius * a.cos(), center.1 + radius * a.sin());
                    let tangent = |a: f32| {
                        (
                            -a.sin() * radius * QUARTER_ARC_KAPPA,
                            a.cos() * radius * QUARTER_ARC_KAPPA,
                        )
                    };
                    let (p0, p3) = (at(angle), at(next));
                    let (t0, t3) = (tangent(angle), tangent(next));
                    point(&mut out, (p0.0 + t0.0, p0.1 + t0.1));
                    point(&mut out, (p3.0 - t3.0, p3.1 - t3.1));
                    point(&mut out, p3);
                    out.push_str("c\n");
                    angle = next;
                }
                current = target;
            }
            'Z' => {
                out.push_str("h\n");
                current = start;
            }
            _ => return false,
        }
    }
    content.push_str(&out);
    true
}

/// Commands and numbers out of an SVG path string; commas and spaces separate.
struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    fn new(d: &'a str) -> Self {
        Self { rest: d }
    }

    fn skip_separators(&mut self) {
        self.rest = self
            .rest
            .trim_start_matches(|c: char| c == ' ' || c == ',' || c.is_whitespace());
    }

    fn command(&mut self) -> Option<char> {
        self.skip_separators();
        let mut chars = self.rest.chars();
        let command = chars.next().filter(char::is_ascii_alphabetic)?;
        self.rest = chars.as_str();
        Some(command)
    }

    fn number(&mut self) -> Option<f32> {
        self.skip_separators();
        let end = self
            .rest
            .char_indices()
            .find(|&(index, c)| {
                !(c.is_ascii_digit()
                    || c == '.'
                    || c == 'e'
                    || ((c == '-' || c == '+') && index == 0))
            })
            .map_or(self.rest.len(), |(index, _)| index);
        let value = self.rest[..end].parse().ok()?;
        self.rest = &self.rest[end..];
        Some(value)
    }

    fn pair(&mut self) -> Option<(f32, f32)> {
        Some((self.number()?, self.number()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pdf(d: &str) -> Option<String> {
        let mut out = String::new();
        append_svg_path(&mut out, d, 100.0).then_some(out)
    }

    #[test]
    fn lines_flip_into_pdf_space() {
        assert_eq!(pdf("M0,0L10,20Z").unwrap(), "0 100 m\n10 80 l\nh\n");
        assert_eq!(pdf("M1 2 L3 4").unwrap(), "1 98 m\n3 96 l\n");
    }

    #[test]
    fn quadratics_become_the_same_cubic() {
        // From (0,0), control (30,0), to (30,30): the cubic controls sit 2/3 of the
        // way from each end toward the control: (20,0) and (30,10), y flipped.
        assert_eq!(
            pdf("M0 0 Q30 0 30 30").unwrap(),
            "0 100 m\n20 100 30 90 30 70 c\n"
        );
    }

    #[test]
    fn a_join_disc_is_four_quarter_arcs_ending_where_it_started() {
        let out = pdf("M8,10A2,2 0 1 0 12,10A2,2 0 1 0 8,10Z").unwrap();
        assert_eq!(out.matches(" c\n").count(), 4);
        assert!(out.ends_with("8 90 c\nh\n"), "{out}");
    }

    #[test]
    fn disc_winds_like_the_ribbon_quads() {
        // Shoelace over the on-curve points of the disc, in PAGE space (y down):
        // positive, the orientation the ribbon builders normalize quads to.
        let out = pdf("M8,10A2,2 0 1 0 12,10A2,2 0 1 0 8,10Z").unwrap();
        let mut points = vec![(8.0_f32, 10.0_f32)];
        for line in out.lines().filter(|line| line.ends_with(" c")) {
            let values: Vec<f32> = line.split(' ').filter_map(|v| v.parse().ok()).collect();
            points.push((values[4], 100.0 - values[5]));
        }
        let area: f32 = points
            .windows(2)
            .map(|w| w[0].0 * w[1].1 - w[1].0 * w[0].1)
            .sum();
        assert!(area > 0.0, "{points:?}");
    }

    #[test]
    fn anything_outside_the_subset_appends_nothing() {
        let mut out = String::from("keep");
        assert!(!append_svg_path(&mut out, "M0 0 C1 1 2 2 3 3", 100.0));
        assert!(!append_svg_path(&mut out, "M0 0 L1", 100.0));
        assert_eq!(out, "keep");
    }
}
