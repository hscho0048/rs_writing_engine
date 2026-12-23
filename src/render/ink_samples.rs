//! Centreline sampling for the ink path: arc-length resampling, the value and
//! width smoothing passes and Chaikin corner cutting. Split out of ink_path.rs; the
//! names match the JS oracle (frontend render-ribbon.js) for the parity gate.

use super::ink_path::InkPoint;
use super::js_number::js_hypot;

/// Hard ceiling on resampled centreline samples, as a backstop rather than a
/// shaping parameter: every builder already bounds its own sample count
/// (`ribbon_spacing`, `FOUNTAIN_MAX_SAMPLES`), and no fixture comes within two
/// orders of magnitude of this. It exists because `collect_stroke_samples`
/// walks a segment in fixed steps, so any arithmetic that leaves `spacing`
/// non-advancing — zero, or a segment end that a finite step never reaches —
/// turns the loop into a freeze of the whole host under its engine mutex. With
/// the cap, the same arithmetic hole degrades into an ugly stroke instead.
const MAX_RESAMPLE_SAMPLES: usize = 65_536;

/// A resampled centreline sample. `angle` is the segment direction recorded at
/// resample time; Chaikin drops it for the points it interpolates, so only the
/// two endpoints keep one — exactly the JS behaviour the cusp fallback relies on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sample {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) width: f64,
    pub(super) angle: Option<f64>,
}

// --- resampling -------------------------------------------------------------

/// Arc-length resample at `spacing` (render-ribbon.js `forEachStrokeSample` +
/// `collectStrokeSamples`, always from scratch — the wet-preview resume path has
/// no committed-side equivalent).
pub(super) fn collect_stroke_samples(points: &[InkPoint], spacing: f64) -> Vec<Sample> {
    if points.len() == 1 {
        return vec![Sample {
            x: points[0].x,
            y: points[0].y,
            width: points[0].width,
            angle: Some(0.0),
        }];
    }

    let mut samples = Vec::new();
    let mut travelled = 0.0_f64;
    let mut next_sample_at = 0.0_f64;
    for index in 1..points.len() {
        let previous = points[index - 1];
        let point = points[index];
        let dx = point.x - previous.x;
        let dy = point.y - previous.y;
        let distance = js_hypot(dx, dy);
        if distance <= 0.001 {
            continue;
        }

        let segment_start = travelled;
        let segment_end = travelled + distance;
        let angle = dy.atan2(dx);
        while next_sample_at <= segment_end {
            // Backstop, not a shaping rule: see MAX_RESAMPLE_SAMPLES.
            if samples.len() >= MAX_RESAMPLE_SAMPLES {
                return samples;
            }
            if next_sample_at >= segment_start {
                let t = (next_sample_at - segment_start) / distance;
                samples.push(Sample {
                    x: previous.x + dx * t,
                    y: previous.y + dy * t,
                    width: previous.width + (point.width - previous.width) * t,
                    angle: Some(angle),
                });
            }
            next_sample_at += spacing;
        }
        travelled = segment_end;
    }
    samples
}

pub(super) fn path_length(points: &[InkPoint]) -> f64 {
    let mut length = 0.0;
    for index in 1..points.len() {
        length += js_hypot(
            points[index].x - points[index - 1].x,
            points[index].y - points[index - 1].y,
        );
    }
    length
}

/// Commit-grade sampling step (render-ribbon.js `ribbonSpacing`): fine detail
/// on short strokes. `length / 110` coarsens longer ones, but never past about
/// a pen width or loops get cut off; `length / 4000` is the hard sample bound.
pub(super) fn ribbon_spacing(base: f64, length: f64) -> f64 {
    (base * 0.3)
        .max((length / 110.0).min(base.max(2.5)))
        .max(length / 4000.0)
}

/// The walk in `collect_stroke_samples` stops up to one step short of the pen-up
/// point (render-ribbon.js `withEndSample`): move the last sample onto it, or
/// add it when the gap is half a step or more.
pub(super) fn reach_end(samples: &mut Vec<Sample>, end: InkPoint, spacing: f64) {
    let Some(&last) = samples.last() else { return };
    let (dx, dy) = (end.x - last.x, end.y - last.y);
    let gap = js_hypot(dx, dy);
    if gap <= 0.001 {
        return;
    }
    if gap < spacing * 0.5 {
        samples.pop();
    }
    samples.push(Sample {
        x: end.x,
        y: end.y,
        width: end.width,
        angle: Some(dy.atan2(dx)),
    });
}

// --- smoothing --------------------------------------------------------------

/// One low-pass pass with the endpoints pinned (render-ribbon.js
/// `smoothValues`). Reads the input array throughout, like `Array#map` does.
pub(super) fn smooth_values(values: &[f64]) -> Vec<f64> {
    if values.len() < 3 {
        return values.to_vec();
    }
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            if index == 0 || index == values.len() - 1 {
                *value
            } else {
                values[index - 1] * 0.18 + value * 0.64 + values[index + 1] * 0.18
            }
        })
        .collect()
}

pub(super) fn smooth_width_series(values: Vec<f64>, passes: usize) -> Vec<f64> {
    let mut out = values;
    for _ in 0..passes {
        out = smooth_values(&out);
    }
    out
}

/// How much of its width a stroke may lose per unit of length (render-ribbon.js
/// `limitWidthSlope`, which says why).
const MAX_WIDTH_SLOPE: f64 = 0.1;
/// ...within this many widths of either end.
const END_WIDTHS: f64 = 4.0;

/// Widen the half widths near both ends where they fall faster than
/// [`MAX_WIDTH_SLOPE`].
pub(super) fn limit_width_slope(samples: &[Sample], half_widths: &[f64], base: f64) -> Vec<f64> {
    let mut out = half_widths.to_vec();
    let step = |index: usize| {
        js_hypot(
            samples[index].x - samples[index - 1].x,
            samples[index].y - samples[index - 1].y,
        )
    };
    let last = out.len().saturating_sub(1);
    let mut from = last;
    let mut left = base * END_WIDTHS;
    while from > 0 && left > 0.0 {
        left -= step(from);
        from -= 1;
    }
    let mut to = 0;
    let mut left = base * END_WIDTHS;
    while to < last && left > 0.0 {
        left -= step(to + 1);
        to += 1;
    }
    for index in from + 1..=last {
        out[index] = out[index].max(out[index - 1] - step(index) * MAX_WIDTH_SLOPE * 0.5);
    }
    for index in (1..=to).rev() {
        out[index - 1] = out[index - 1].max(out[index] - step(index) * MAX_WIDTH_SLOPE * 0.5);
    }
    out
}

/// Chaikin corner-cutting, carrying width along each cut. The interpolated
/// points have no `angle`; the two originals keep theirs.
/// `keep_corners`: a sharp turn stays where the pen made it; cutting it off would
/// take a quarter of the step with it.
pub(super) fn chaikin_smooth(
    points: Vec<Sample>,
    iterations: usize,
    keep_corners: bool,
) -> Vec<Sample> {
    let mut current = points;
    for _ in 0..iterations {
        if current.len() < 3 {
            break;
        }
        let mut next = Vec::with_capacity(current.len() * 2);
        next.push(current[0]);
        for index in 0..current.len() - 1 {
            let a = current[index];
            let b = current[index + 1];
            next.push(Sample {
                x: a.x + (b.x - a.x) * 0.25,
                y: a.y + (b.y - a.y) * 0.25,
                width: a.width + (b.width - a.width) * 0.25,
                angle: None,
            });
            next.push(Sample {
                x: a.x + (b.x - a.x) * 0.75,
                y: a.y + (b.y - a.y) * 0.75,
                width: a.width + (b.width - a.width) * 0.75,
                angle: None,
            });
            if keep_corners && index < current.len() - 2 {
                let c = current[index + 2];
                let (ux, uy, vx, vy) = (b.x - a.x, b.y - a.y, c.x - b.x, c.y - b.y);
                if ux * vx + uy * vy < 0.3 * js_hypot(ux, uy) * js_hypot(vx, vy) {
                    next.push(b);
                }
            }
        }
        next.push(current[current.len() - 1]);
        current = next;
    }
    current
}
