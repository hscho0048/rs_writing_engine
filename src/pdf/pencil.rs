//! The pencil's grain in an exported PDF: one 1-bit image mask per pass of the
//! stroke, painted in the stroke's colour. The model (paper, density, samples, passes)
//! is the app's own, frontend/screens/render/render-pencil.js; change both.
use std::io::Write;
use std::sync::OnceLock;

use crate::render::ink_path::{base_stroke_width, limited_half_widths, min_half_width, InkPoint};
use crate::render::render_item::{RenderItem, RenderPoint};
use crate::stroke::stroke_point::StrokePoint;
use crate::stroke::width_model::{point_amount, shade_amount, tilt_orientation};

const PAPER_UNITS: usize = 128;
/// Paper heights, and mask pixels, per page unit (288 dpi).
const RES: usize = 4;
/// The least half width a line is rubbed at, in mask pixels (render-pencil.js).
const MIN_HALF_PIXELS: f64 = 0.625;
const PAPER_SIDE: usize = PAPER_UNITS * RES;
/// Densities told apart in the grain table.
const TAKE_STEPS: usize = 64;
const GRAIN_SOFTNESS: f64 = 0.3;
const MAX_COVERAGE: f64 = 0.94;
const FAINT_TONE: f64 = 0.45;
/// Where the density starts to fall across the line and where it ends, in half widths.
const EDGE_START: f64 = 0.25;
const EDGE_END: f64 = 1.35;
const LEAN_SHIFT: f64 = 0.8;
/// Most pixels of one mask, half of a page of A0.
const MAX_MASK_PIXELS: usize = 64_000_000;

fn paper_noise(seed: i32) -> Vec<i32> {
    let mut state = seed as u32;
    (0..PAPER_SIDE * PAPER_SIDE)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 24) as i32
        })
        .collect()
}

fn box_sum(source: &[i32], radius: usize) -> Vec<i32> {
    let mask = PAPER_SIDE - 1;
    let around = |at: usize| (0..=2 * radius).map(move |k| (at + PAPER_SIDE + k - radius) & mask);
    let mut rows = vec![0; source.len()];
    let mut out = vec![0; source.len()];
    for y in 0..PAPER_SIDE {
        let row = &source[y * PAPER_SIDE..(y + 1) * PAPER_SIDE];
        for x in 0..PAPER_SIDE {
            rows[y * PAPER_SIDE + x] = around(x).map(|at| row[at]).sum();
        }
    }
    for y in 0..PAPER_SIDE {
        for at in around(y) {
            for x in 0..PAPER_SIDE {
                out[y * PAPER_SIDE + x] += rows[at * PAPER_SIDE + x];
            }
        }
    }
    out
}

/// Heights 0..=255, evenly distributed: a density of d covers d of the paper.
fn paper_heights() -> &'static [u8] {
    static HEIGHTS: OnceLock<Vec<u8>> = OnceLock::new();
    HEIGHTS.get_or_init(|| {
        let grains = paper_noise(1_234_567);
        let fine = box_sum(&grains, 1);
        let wide = box_sum(&box_sum(&grains, 3), 3);
        let mottle = box_sum(&box_sum(&paper_noise(7_654_321), 2), 2);
        let raw: Vec<i32> = (0..grains.len())
            .map(|at| 308 * fine[at] - 2 * wide[at] + 5 * mottle[at])
            .collect();
        let low = *raw.iter().min().unwrap_or(&0);
        let high = *raw.iter().max().unwrap_or(&0);
        let mut bins = vec![0u64; ((high - low) >> 8) as usize + 1];
        for value in &raw {
            bins[((value - low) >> 8) as usize] += 1;
        }
        let mut seen = 0;
        for bin in &mut bins {
            seen += *bin;
            *bin = 255 * seen / raw.len() as u64;
        }
        raw.iter().map(|value| bins[((value - low) >> 8) as usize] as u8).collect()
    })
}

fn rubbed(height: usize, density: f64) -> f64 {
    let taken = (height as f64 / 255.0 - (1.0 - density * MAX_COVERAGE)) / GRAIN_SOFTNESS + 0.5;
    taken.clamp(0.0, 1.0) * (FAINT_TONE + (1.0 - FAINT_TONE) * density)
}

/// What a grain takes, by [density step][height] (render-pencil.js `grainAlpha`).
fn grains() -> &'static [[f64; 256]] {
    static GRAINS: OnceLock<Vec<[f64; 256]>> = OnceLock::new();
    GRAINS.get_or_init(|| {
        (0..=TAKE_STEPS)
            .map(|step| {
                let density = step as f64 / TAKE_STEPS as f64;
                std::array::from_fn(|height| {
                    if step == 0 {
                        return 0.0;
                    }
                    1.0 - (1.0 - rubbed(height, density))
                        * (1.0 - rubbed(height, density * 0.8))
                        * (1.0 - rubbed(height, density * 0.52))
                })
            })
            .collect()
    })
}

fn edge_share(radius: f64) -> f64 {
    let t = ((radius - EDGE_START) / (EDGE_END - EDGE_START)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

fn lean(point: &RenderPoint) -> StrokePoint {
    let mut lean = StrokePoint::new(0.0, 0.0, 0);
    lean.tilt_x = point.tilt_x;
    lean.tilt_y = point.tilt_y;
    lean
}

fn density(point: &RenderPoint, width: f64, tells_point: bool) -> f64 {
    let pressure = if point.pressure.is_finite() { f64::from(point.pressure) } else { 1.0 }.clamp(0.02, 1.0);
    let lean = lean(point);
    let shade = f64::from(shade_amount(tilt_orientation(&lean).1));
    let on_point = if tells_point { f64::from(point_amount(&lean).unwrap_or(0.0)) } else { 0.0 };
    let pressed = (0.08 + 0.92 * pressure.powf(0.75)).min(1.0) * (1.0 - 0.4 * shade);
    let thin = ((7.0 - width) / 5.0).clamp(0.0, 1.0);
    let broad = ((width - 7.0) / 10.0).clamp(0.0, 1.0);
    let open = (1.0 - pressed * (1.0 - 0.12 * broad))
        * (1.0 - 0.6 * thin * (pressure * 2.5).min(1.0))
        * (1.0 - 0.4 * on_point);
    (1.0 - open).clamp(0.05, 1.0)
}

#[derive(Clone, Copy)]
struct Sample {
    x: f64,
    y: f64,
    half: f64,
    density: f64,
    lean_x: f64,
    lean_y: f64,
    along: f64,
}

impl Sample {
    fn mix(&self, other: &Self, t: f64) -> Self {
        let mix = |a: f64, b: f64| a + (b - a) * t;
        Self {
            x: mix(self.x, other.x),
            y: mix(self.y, other.y),
            half: mix(self.half, other.half),
            density: mix(self.density, other.density),
            lean_x: mix(self.lean_x, other.lean_x),
            lean_y: mix(self.lean_y, other.lean_y),
            along: 0.0,
        }
    }

    fn distance(&self, other: &Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

fn samples(item: &RenderItem) -> Vec<Sample> {
    let base = base_stroke_width(f64::from(item.width));
    let last = item.render_points.len() - 1;
    let mut read: Vec<Sample> = item
        .render_points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            let width = f64::from(point.width);
            let from = &item.render_points[if index == last && last > 0 { last - 1 } else { index }];
            let shade = f64::from(shade_amount(tilt_orientation(&lean(point)).1));
            let (tilt_x, tilt_y) = (f64::from(point.tilt_x), f64::from(point.tilt_y));
            let tilt = tilt_x.hypot(tilt_y);
            let shift = -LEAN_SHIFT * shade / if tilt == 0.0 { 1.0 } else { tilt };
            Sample {
                x: f64::from(point.x),
                y: f64::from(point.y),
                half: (width * 0.5).max(min_half_width(base)),
                density: density(from, width, item.nib_follows_tilt),
                lean_x: shift * tilt_x,
                lean_y: shift * tilt_y,
                along: 0.0,
            }
        })
        .collect();
    let length: f64 = read.windows(2).map(|pair| pair[0].distance(&pair[1])).sum();
    // A dot is as dark and broad as its firmest point.
    if length < base {
        let density = read.iter().map(|point| point.density).fold(0.6, f64::max);
        let half = read.iter().map(|point| point.half).fold(0.0, f64::max);
        for point in &mut read {
            point.density = density;
            point.half = half;
        }
    }
    let spacing = (base * 0.3).clamp(0.6, 3.0).max(length / 8000.0);
    if !spacing.is_finite() {
        return vec![read[0]];
    }
    let mut out = vec![read[0]];
    let mut travelled = 0.0;
    let mut next = spacing;
    for pair in read.windows(2) {
        let distance = pair[0].distance(&pair[1]);
        while distance > 0.0 && next <= travelled + distance {
            out.push(pair[0].mix(&pair[1], (next - travelled) / distance));
            next += spacing;
        }
        travelled += distance;
    }
    if last > 0 && travelled - (next - spacing) > spacing * 0.1 {
        out.push(read[last]);
    }
    for _ in 0..3 {
        let mut before = out[0];
        for index in 1..out.len().saturating_sub(1) {
            let value = out[index];
            out[index] = before.mix(&out[index + 1], 0.5).mix(&value, 0.5);
            before = value;
        }
    }
    let halves = limited_half_widths(
        &out
            .iter()
            .map(|sample| InkPoint { x: sample.x, y: sample.y, width: sample.half * 2.0 })
            .collect::<Vec<_>>(),
        base,
    );
    let mut along = 0.0;
    for index in 0..out.len() {
        if index > 0 {
            along += out[index].distance(&out[index - 1]);
        }
        out[index].half = halves[index];
        out[index].along = along;
    }
    out
}

/// Where the line turns back on itself (render-pencil.js `passCuts`).
fn pass_cuts(samples: &[Sample]) -> Vec<usize> {
    let mut cuts = vec![0];
    let mut far = 0;
    let mut farthest = 0.0;
    for index in 1..samples.len() {
        let distance = samples[index].distance(&samples[cuts[cuts.len() - 1]]);
        if distance >= farthest {
            farthest = distance;
            far = index;
        } else if farthest - distance > (samples[far].half * 1.2).max(1.0) {
            let cut = far;
            cuts.push(cut);
            farthest = 0.0;
            for back in cut + 1..=index {
                let gone = samples[back].distance(&samples[cut]);
                if gone >= farthest {
                    farthest = gone;
                    far = back;
                }
            }
        }
    }
    cuts
}

/// JS `stableHash`: FNV-1a over UTF-16 units.
fn stable_hash(text: &str) -> u32 {
    text.encode_utf16()
        .fold(2_166_136_261, |hash: u32, unit| (hash ^ u32::from(unit)).wrapping_mul(16_777_619))
}

/// One pass of a pencil stroke: a 1-bit mask, set bits painted, in page units.
pub(super) struct PencilMask {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: usize,
    pub(super) height: usize,
    bits: Vec<u8>,
}

impl PencilMask {
    /// The mask's size on the page.
    pub(super) fn size(&self) -> (f32, f32) {
        (self.width as f32 / RES as f32, self.height as f32 / RES as f32)
    }

    /// The image XObject, dictionary and stream.
    pub(super) fn object(&self) -> Vec<u8> {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        // Writing to a Vec cannot fail.
        let _ = encoder.write_all(&self.bits);
        let data = encoder.finish().unwrap_or_default();
        let mut object = format!(
            "<< /Type /XObject /Subtype /Image /ImageMask true /BitsPerComponent 1 /Decode [1 0] \
             /Width {} /Height {} /Filter /FlateDecode /Length {} >>\nstream\n",
            self.width,
            self.height,
            data.len()
        )
        .into_bytes();
        object.extend_from_slice(&data);
        object.extend_from_slice(b"\nendstream\n");
        object
    }
}

struct Canvas {
    left: i64,
    top: i64,
    width: usize,
    height: usize,
}

impl Canvas {
    /// The density each pixel gets from one stretch of the line, in TAKE_STEPS, and how
    /// much lighter it is for a line rubbed wider than it is.
    fn rub(&self, samples: &[Sample], from: usize, to: usize, weight: impl Fn(&Sample) -> f64) -> Vec<(u8, f32)> {
        let mut rub = vec![(0u8, 1.0f32); self.width * self.height];
        let res = RES as f64;
        let last = samples.len() - 1;
        let heading = |index: usize| {
            let (a, b) = (&samples[index.saturating_sub(1)], &samples[(index + 1).min(last)]);
            let length = a.distance(b);
            let length = if length == 0.0 { 1.0 } else { length };
            ((b.x - a.x) / length, (b.y - a.y) / length)
        };
        let along = |a: (f64, f64), b: (f64, f64)| a.0 * b.0 + a.1 * b.1;
        let mut index = from;
        loop {
            let a = &samples[index];
            // As far as one straight piece goes: not past a bend, nor more than the width.
            let mut next = to.min(index + 1);
            let start = heading(index);
            while next < to && samples[next + 1].along - a.along < a.half * 2.0 {
                if along(start, heading(next + 1)) < 0.98 {
                    break;
                }
                next += 1;
            }
            let b = &samples[next];
            // Where a stretch ends on the way, another carries the line on: no round end.
            let round_start =
                index > from || index == 0 || along(start, heading(last.min(index + 1))) < 0.985;
            let round_end = next < to || next == last;
            let (ax, ay) = (a.x * res - self.left as f64, a.y * res - self.top as f64);
            let (dx, dy) = (b.x * res - self.left as f64 - ax, b.y * res - self.top as f64 - ay);
            let square = dx * dx + dy * dy;
            let (ra, rb) = ((a.half * res).max(MIN_HALF_PIXELS), (b.half * res).max(MIN_HALF_PIXELS));
            let (fa, fb) = (a.half * res / ra, b.half * res / rb);
            let steps = TAKE_STEPS as f64;
            let (da, db) = (a.density * weight(a) * steps, b.density * weight(b) * steps);
            let reach = ra.max(rb) * EDGE_END;
            let leaning = a.lean_x * a.lean_x + a.lean_y * a.lean_y;
            let clip = |value: f64, end: usize| value.clamp(0.0, end as f64) as usize;
            for y in clip((ay.min(ay + dy) - reach).floor(), self.height)..clip((ay.max(ay + dy) + reach).ceil(), self.height) {
                for x in clip((ax.min(ax + dx) - reach).floor(), self.width)..clip((ax.max(ax + dx) + reach).ceil(), self.width) {
                    let (px, py) = (x as f64 + 0.5 - ax, y as f64 + 0.5 - ay);
                    let t = if square > 0.0 { (px * dx + py * dy) / square } else { 0.0 };
                    if (t < 0.0 && !round_start) || (t > 1.0 && !round_end) {
                        continue;
                    }
                    let t = t.clamp(0.0, 1.0);
                    let half = ra + (rb - ra) * t;
                    let (ex, ey) = ((px - dx * t) / half, (py - dy * t) / half);
                    let mut radius = ex.hypot(ey);
                    if radius >= EDGE_END {
                        continue;
                    }
                    if leaning > 1e-4 && radius < 1.0 {
                        // The core lies off centre by `lean`, the edge does not.
                        let (ex, ey) = (ex - a.lean_x, ey - a.lean_y);
                        let dot = a.lean_x * ex + a.lean_y * ey;
                        radius = (dot + (dot * dot + (1.0 - leaning) * (ex * ex + ey * ey)).sqrt()) / (1.0 - leaning);
                    }
                    let value = ((da + (db - da) * t) * edge_share(radius) + 0.5) as u8;
                    let at = &mut rub[y * self.width + x];
                    if value > at.0 {
                        *at = (value, (fa + (fb - fa) * t) as f32);
                    }
                }
            }
            if next == index || next == to {
                return rub;
            }
            index = next;
        }
    }
}

/// The stroke's grain, a mask per pass, bottom one first. None for a stroke with a pass
/// too large for one: the caller fills its silhouette.
pub(super) fn pencil_masks(item: &RenderItem) -> Vec<PencilMask> {
    if item.render_points.is_empty() {
        return Vec::new();
    }
    let samples = samples(item);
    let cuts = pass_cuts(&samples);
    let paper = paper_heights();
    let grains = grains();
    let res = RES as f64;
    let anchor = ((samples[0].x * res).round() as i64, (samples[0].y * res).round() as i64);
    let phase = |pass: usize| stable_hash(&format!("{}:{pass}", item.stroke_id));
    let mut masks = Vec::new();
    for pass in 0..cuts.len() {
        let from = cuts[pass];
        let to = cuts.get(pass + 1).copied().unwrap_or(samples.len() - 1);
        let reach = samples[from..=to].iter().map(|s| s.half.max(MIN_HALF_PIXELS / RES as f64) * EDGE_END).fold(0.0, f64::max);
        let bound = |pick: fn(&Sample) -> f64| {
            samples[from..=to]
                .iter()
                .map(pick)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(v), high.max(v)))
        };
        let ((left, right), (top, bottom)) = (bound(|s| s.x), bound(|s| s.y));
        if ![left, right, top, bottom, reach].iter().all(|value| value.is_finite()) {
            continue;
        }
        let (left, top) = (((left - reach) * res).floor(), ((top - reach) * res).floor());
        let (width, height) = (((right + reach) * res).ceil() - left, ((bottom + reach) * res).ceil() - top);
        if width * height > MAX_MASK_PIXELS as f64 {
            return Vec::new();
        }
        let canvas = Canvas { left: left as i64, top: top as i64, width: width as usize, height: height as usize };
        let mut layers = Vec::new();
        if pass + 1 < cuts.len() {
            let end = samples[to].along;
            let fade = match (samples[to].half * 2.0).min((end - samples[from].along) * 0.5) {
                0.0 => 1.0,
                fade => fade,
            };
            let leaving = |s: &Sample| ((end - s.along) / fade).min(1.0);
            let mut enter = to;
            while enter > from && end - samples[enter].along < fade {
                enter -= 1;
            }
            let entering = |s: &Sample| {
                let left = (s.density * leaving(s)).min(0.999);
                (1.0 - (1.0 - s.density) / (1.0 - left)).max(0.0) / s.density
            };
            layers.push((phase(pass), canvas.rub(&samples, from, to, leaving)));
            layers.push((phase(pass + 1), canvas.rub(&samples, enter, to, entering)));
        } else {
            layers.push((phase(pass), canvas.rub(&samples, from, to, |_| 1.0)));
        }
        let row_bytes = canvas.width.div_ceil(8);
        let mut bits = vec![0u8; row_bytes * canvas.height];
        let side = PAPER_SIDE as i64;
        let height_at = |x: i64, y: i64| paper[(y.rem_euclid(side) * side + x.rem_euclid(side)) as usize];
        // Half-taken grains by chance, from another corner of the paper.
        let mut inked = false;
        for y in 0..canvas.height {
            for x in 0..canvas.width {
                let (px, py) = (canvas.left + x as i64, canvas.top + y as i64);
                let mut bare = 1.0;
                for (phase, rub) in &layers {
                    let (taken, fade) = rub[y * canvas.width + x];
                    let taken = usize::from(taken);
                    if taken == 0 {
                        continue;
                    }
                    let units = PAPER_UNITS as i64 - 1;
                    let height = height_at(
                        px - anchor.0 + (i64::from(*phase) & units) * RES as i64,
                        py - anchor.1 + (i64::from(*phase >> 8) & units) * RES as i64,
                    );
                    bare *= 1.0 - grains[taken][height as usize] * f64::from(fade);
                }
                let chance = (stable_dither(px, py) as f64 + 0.5) / 256.0;
                if 1.0 - bare > chance {
                    bits[y * row_bytes + x / 8] |= 0x80 >> (x % 8);
                    inked = true;
                }
            }
        }
        if inked {
            masks.push(PencilMask {
                x: canvas.left as f32 / RES as f32,
                y: canvas.top as f32 / RES as f32,
                width: canvas.width,
                height: canvas.height,
                bits,
            });
        }
    }
    masks
}

fn stable_dither(x: i64, y: i64) -> u8 {
    let mut value = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    value ^= value >> 15;
    value = value.wrapping_mul(0x2C1B_3C6D);
    (value >> 24) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::stroke::Stroke;
    use crate::stroke::stroke_style::StrokeStyle;
    use crate::tool::tool_type::ToolType;

    /// The same numbers as render-pencil.selfcheck.cjs.
    #[test]
    fn the_paper_is_the_apps_own() {
        let heights = paper_heights();
        let hash = heights
            .iter()
            .fold(2_166_136_261u32, |hash, height| (hash ^ u32::from(*height)).wrapping_mul(16_777_619));
        assert_eq!(hash, PAPER_HASH);
        let mean = heights.iter().map(|h| f64::from(*h)).sum::<f64>() / heights.len() as f64;
        assert!((mean - 127.5).abs() < 1.0, "even heights, {mean}");
    }
    const PAPER_HASH: u32 = 915_400_786;

    fn stroke(points: Vec<(f32, f32)>, width: f32, pressure: f32, tilt_x: f32) -> RenderItem {
        let style = StrokeStyle {
            tilt_enabled: true,
            tilt_dynamics: true,
            nib_follows_tilt: true,
            pressure_enabled: true,
            ..StrokeStyle::pen("#3f403d", width)
        };
        let points = points
            .into_iter()
            .enumerate()
            .map(|(index, (x, y))| {
                let mut point = StrokePoint::new(x, y, index as u64);
                point.pressure = pressure;
                point.tilt_x = tilt_x;
                point
            })
            .collect();
        RenderItem::from_stroke(&Stroke::new("s".into(), "p".into(), ToolType::Pencil, style, points, 0), false)
    }

    fn line(pressure: f32, tilt_x: f32) -> RenderItem {
        stroke((0..40).map(|i| (100.0 + 5.0 * i as f32, 100.0)).collect(), 4.0, pressure, tilt_x)
    }

    /// Painted share of the silhouette.
    fn coverage(item: &RenderItem) -> f64 {
        let masks = pencil_masks(item);
        let painted: u32 = masks.iter().flat_map(|mask| &mask.bits).map(|byte| byte.count_ones()).sum();
        let width = f64::from(item.render_points[20].width);
        f64::from(painted) / (195.0 * width * (RES * RES) as f64)
    }

    #[test]
    fn pressing_darkens_and_laying_down_pales() {
        let (light, firm) = (coverage(&line(0.2, 24.0)), coverage(&line(0.8, 24.0)));
        assert!(light < firm * 0.75, "{light} {firm}");
        let (upright, flat) = (coverage(&line(0.5, 2.0)), coverage(&line(0.5, 60.0)));
        assert!(flat < upright * 0.7, "{flat} {upright}");
    }

    /// A line thinner than a mask pixel used to fall between the pixels.
    #[test]
    fn a_thin_line_has_its_ink_wherever_it_falls() {
        for width in [0.1f32, 0.3] {
            let inks: Vec<f64> = [0.0f32, 0.05, 0.1, 0.15, 0.2]
                .map(|offset| {
                    let points = (0..80).map(|i| (10.0 + 3.0 * i as f32, 50.0 + offset)).collect();
                    let set: u32 = pencil_masks(&stroke(points, width, 1.0, 0.0))
                        .iter()
                        .flat_map(|mask| mask.bits.iter())
                        .map(|byte| byte.count_ones())
                        .sum();
                    f64::from(set) / (RES * RES) as f64 / 237.0 / f64::from(width)
                })
                .into();
            let (low, high) = inks.iter().fold((f64::MAX, 0.0f64), |(l, h), &v| (l.min(v), h.max(v)));
            assert!(low > 0.4 && high / low < 1.5, "{width}: {inks:?}");
        }
    }

    #[test]
    fn a_stroke_that_turns_back_is_a_mask_per_pass() {
        let there_and_back = (0..40).map(|i| (100.0 + 5.0 * (20 - (i - 20i32).abs()) as f32, 100.0)).collect();
        assert_eq!(pencil_masks(&stroke(there_and_back, 4.0, 0.6, 24.0)).len(), 2);
        assert_eq!(pencil_masks(&line(0.6, 24.0)).len(), 1);
        assert_eq!(pencil_masks(&stroke(vec![(50.0, 50.0)], 4.0, 0.6, 24.0)).len(), 1, "a tap is a dot");
        assert!(pencil_masks(&stroke(vec![(0.0, 0.0), (f32::MAX, 0.0)], 4.0, 0.6, 24.0)).is_empty());
    }
}
