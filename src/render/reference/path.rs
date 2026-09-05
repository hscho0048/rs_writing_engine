//! SVG path data -> `tiny_skia::Path`, for the exact grammar the engine emits.
//!
//! Deliberately NOT a general SVG path parser. `render::ink_path` is the only
//! producer of the strings this reads, and it emits five commands, all absolute:
//!
//! | command | producer                                   | shape              |
//! |---------|--------------------------------------------|--------------------|
//! | `M`     | every builder                              | subpath start      |
//! | `L`     | `points_to_path` tail, `quad` corners      | line               |
//! | `Q`     | `points_to_path` midpoint curve            | quadratic          |
//! | `Z`     | `quad`, `disc_at`                          | close              |
//! | `A`     | `disc_at` (join/cap discs)                 | circular half-arc  |
//!
//! Anything else is a contract violation, not an input to handle: the host that
//! draws these strings is a browser, which would silently draw something else
//! instead of telling anyone. So an unknown command panics, and so does an `A`
//! that is not the circular, unrotated arc `disc_at` produces.
//!
//! The task brief for this module said the contract was "M/L only". It is not,
//! and never was — see the table. `path_d` carries `Q` (the constant-width
//! branch is a quadratic-through-midpoints centreline) and `Z` (every ribbon
//! quad closes), and `path_joins` is built entirely out of `A`.

use tiny_skia::{Path, PathBuilder};

/// Parse one engine-emitted path. `None` for an empty string (several builders
/// return one for a stroke too short to draw) or a path with no drawable area.
///
/// # Panics
///
/// On any command outside `M`/`L`/`Q`/`Z`/`A`, on the wrong argument count for a
/// command, on an unparseable number, and on an `A` whose radii differ or whose
/// x-axis rotation is non-zero. All of those mean the producer changed shape
/// without this reader being told.
pub fn parse_path(d: &str) -> Option<Path> {
    if d.trim().is_empty() {
        return None;
    }
    let mut builder = PathBuilder::new();
    // Where the pen is, and where the current subpath started — `A` needs the
    // first to compute its centre, `Z` needs the second to resume from.
    let mut current = (0.0_f32, 0.0_f32);
    let mut subpath_start = (0.0_f32, 0.0_f32);

    for (command, args) in commands(d) {
        match command {
            'M' => {
                expect(&args, 2, command, d);
                current = (args[0], args[1]);
                subpath_start = current;
                builder.move_to(current.0, current.1);
            }
            'L' => {
                expect(&args, 2, command, d);
                current = (args[0], args[1]);
                builder.line_to(current.0, current.1);
            }
            'Q' => {
                expect(&args, 4, command, d);
                current = (args[2], args[3]);
                builder.quad_to(args[0], args[1], current.0, current.1);
            }
            'Z' => {
                expect(&args, 0, command, d);
                builder.close();
                current = subpath_start;
            }
            'A' => {
                expect(&args, 7, command, d);
                current = arc_to(&mut builder, current, &args, d);
            }
            other => panic!(
                "reference renderer: `{other}` is not a command render::ink_path emits \
                 (M/L/Q/Z/A only) — in {d:.120}"
            ),
        }
    }
    builder.finish()
}

/// Split into `(command, arguments)`. Numbers are separated by whitespace,
/// commas, or a leading sign; a letter ends the previous argument list and
/// starts a new command — including a letter that is not a command at all, so
/// `parse_path` sees it and rejects it rather than choking on `0C1` as a number.
/// The one letter that is not a boundary is an exponent's `e`/`E`, which can
/// only follow a digit and which `js_number_to_string` really does emit.
fn commands(d: &str) -> Vec<(char, Vec<f32>)> {
    let mut out: Vec<(char, Vec<f32>)> = Vec::new();
    let mut number = String::new();
    let flush = |number: &mut String, out: &mut Vec<(char, Vec<f32>)>| {
        if number.is_empty() {
            return;
        }
        let value: f32 = number
            .parse()
            .unwrap_or_else(|_| panic!("reference renderer: `{number}` is not a number"));
        number.clear();
        out.last_mut()
            .expect("a number before any command is a malformed path")
            .1
            .push(value);
    };

    for character in d.chars() {
        let exponent = matches!(character, 'e' | 'E')
            && number.ends_with(|previous: char| previous.is_ascii_digit() || previous == '.');
        if character.is_ascii_alphabetic() && !exponent {
            flush(&mut number, &mut out);
            out.push((character, Vec::new()));
        } else if character.is_whitespace() || character == ',' {
            flush(&mut number, &mut out);
        } else if (character == '-' || character == '+')
            && !number.is_empty()
            && !number.ends_with(['e', 'E'])
        {
            // `10-5` is two numbers; `1e-5` is one.
            flush(&mut number, &mut out);
            number.push(character);
        } else {
            number.push(character);
        }
    }
    flush(&mut number, &mut out);
    out
}

fn expect(args: &[f32], count: usize, command: char, d: &str) {
    assert!(
        args.len() == count,
        "reference renderer: `{command}` takes {count} arguments, got {} — in {d:.120}",
        args.len()
    );
}

/// The circular arc `disc_at` emits, as cubic Béziers. Returns the new pen
/// position.
///
/// Endpoint -> centre parameterization, SVG 1.1 F.6.5, specialized to `rx == ry`
/// and a zero x-axis rotation because that is the only arc the engine produces.
fn arc_to(builder: &mut PathBuilder, from: (f32, f32), args: &[f32], d: &str) -> (f32, f32) {
    let (rx, ry, rotation) = (args[0] as f64, args[1] as f64, args[2] as f64);
    let large_arc = args[3] != 0.0;
    let sweep = args[4] != 0.0;
    let to = (args[5], args[6]);
    assert!(
        (rx - ry).abs() < 1e-9 && rotation == 0.0,
        "reference renderer: only the circular, unrotated arc `disc_at` emits is supported, \
         got rx={rx} ry={ry} rotation={rotation} — in {d:.120}"
    );

    let (x1, y1) = (from.0 as f64, from.1 as f64);
    let (x2, y2) = (to.0 as f64, to.1 as f64);
    // SVG: a zero radius, or coincident endpoints, degenerates to a line.
    if rx <= 0.0 || (x1 - x2).abs() < f64::EPSILON && (y1 - y2).abs() < f64::EPSILON {
        builder.line_to(to.0, to.1);
        return to;
    }

    let (dx, dy) = ((x1 - x2) / 2.0, (y1 - y2) / 2.0);
    let span = dx * dx + dy * dy;
    // Scale the radius up when the endpoints are further apart than it can span
    // (SVG F.6.6), so a rounding-narrowed radius still produces the half-circle.
    let radius = rx.max(span.sqrt());
    let factor = ((radius * radius - span) / span).max(0.0).sqrt();
    let sign = if large_arc == sweep { 1.0 } else { -1.0 };
    let (cx, cy) = (
        sign * factor * dy + (x1 + x2) / 2.0,
        -sign * factor * dx + (y1 + y2) / 2.0,
    );

    let start = (y1 - cy).atan2(x1 - cx);
    let end = (y2 - cy).atan2(x2 - cx);
    let mut sweep_angle = end - start;
    if !sweep && sweep_angle > 0.0 {
        sweep_angle -= std::f64::consts::TAU;
    } else if sweep && sweep_angle < 0.0 {
        sweep_angle += std::f64::consts::TAU;
    }

    // A cubic approximates a circular arc well up to a quarter turn; past that
    // the error is visible at the radii a join disc uses.
    let segments = (sweep_angle.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let step = sweep_angle / segments as f64;
    let handle = 4.0 / 3.0 * (step / 4.0).tan();
    let mut angle = start;
    for _ in 0..segments {
        let next = angle + step;
        let (sin_a, cos_a) = angle.sin_cos();
        let (sin_b, cos_b) = next.sin_cos();
        builder.cubic_to(
            (cx + radius * (cos_a - handle * sin_a)) as f32,
            (cy + radius * (sin_a + handle * cos_a)) as f32,
            (cx + radius * (cos_b + handle * sin_b)) as f32,
            (cy + radius * (sin_b - handle * cos_b)) as f32,
            (cx + radius * cos_b) as f32,
            (cy + radius * sin_b) as f32,
        );
        angle = next;
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ribbon_quad_parses_to_a_closed_four_corner_subpath() {
        let path = parse_path("M0,0L10,0L10,4L0,4Z").expect("a quad");
        let bounds = path.bounds();
        assert_eq!((bounds.left(), bounds.top()), (0.0, 0.0));
        assert_eq!((bounds.right(), bounds.bottom()), (10.0, 4.0));
    }

    #[test]
    fn the_join_disc_parses_to_a_circle() {
        // Exactly what `disc_at(10, 10, 3)` emits.
        let path = parse_path("M7,10A3,3 0 1 0 13,10A3,3 0 1 0 7,10Z").expect("a disc");
        let bounds = path.bounds();
        assert!((bounds.left() - 7.0).abs() < 0.01, "{bounds:?}");
        assert!((bounds.right() - 13.0).abs() < 0.01, "{bounds:?}");
        assert!((bounds.top() - 7.0).abs() < 0.01, "{bounds:?}");
        assert!((bounds.bottom() - 13.0).abs() < 0.01, "{bounds:?}");
    }

    #[test]
    fn a_quadratic_centreline_parses() {
        let path = parse_path("M1 2 Q3 4 5 6 L7 8").expect("a centreline");
        assert_eq!(path.len(), 3);
    }

    #[test]
    fn empty_and_blank_paths_draw_nothing() {
        assert!(parse_path("").is_none());
        assert!(parse_path("   ").is_none());
    }

    // The engine's number formatting is JS `Number#toString`, which switches to
    // exponent form; `e` must not be mistaken for a command.
    #[test]
    fn an_exponent_is_a_number_not_a_command() {
        let path = parse_path("M1e2 0L1 1e-2").expect("a line");
        let bounds = path.bounds();
        assert_eq!(bounds.right(), 100.0);
    }

    #[test]
    #[should_panic(expected = "is not a command render::ink_path emits")]
    fn an_unknown_command_is_a_contract_violation() {
        parse_path("M0,0C1,1 2,2 3,3");
    }

    #[test]
    #[should_panic(expected = "only the circular, unrotated arc")]
    fn an_elliptical_arc_is_a_contract_violation() {
        parse_path("M0,0A3,5 0 1 0 6,0Z");
    }
}
