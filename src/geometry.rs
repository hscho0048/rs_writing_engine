use serde::{Deserialize, Serialize};

/// Largest coordinate magnitude the engine will carry, in page units.
///
/// Pages are ~1000-2000 units across, so this is four orders of magnitude of
/// headroom — no real document approaches it. It exists because a coordinate
/// that escapes the finite range is not a big stroke, it is a hang: the ink
/// path resampler walks a segment in fixed steps, and an infinite segment end
/// never arrives (`render::ink_path::collect_stroke_samples`). Everything runs
/// under one mutex in the host, so that freezes the whole app.
///
/// `f32` keeps unit precision to ~1.7e7, so clamping here also keeps a clamped
/// coordinate meaningfully ordered rather than collapsing onto a few values.
pub const MAX_COORDINATE: f32 = 1.0e7;

/// A coordinate the rest of the engine can rely on: finite and within
/// [`MAX_COORDINATE`]. Non-finite input clamps to the range's edge (`NaN` to 0)
/// rather than being rejected, so a garbage sample degrades one point instead of
/// dropping the pointer event that carries the stroke's lifecycle.
pub fn clamp_coordinate(value: f32) -> f32 {
    if value.is_nan() {
        return 0.0;
    }
    value.clamp(-MAX_COORDINATE, MAX_COORDINATE)
}

/// A finite, non-negative dimension (stroke width, radius). `NaN` and negatives
/// collapse to `fallback`; the range cap is [`MAX_COORDINATE`] so a width can
/// never inflate a bounding box out of the finite range.
pub fn clamp_dimension(value: f32, fallback: f32) -> f32 {
    if !value.is_finite() || value < 0.0 {
        return fallback;
    }
    value.min(MAX_COORDINATE)
}

/// A finite value in `[min, max]`, with `NaN` mapped to `fallback`.
pub fn clamp_ratio(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_nan() {
        return fallback;
    }
    value.clamp(min, max)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance_to(&self, other: Point) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn from_points(points: &[Point]) -> Self {
        if points.is_empty() {
            return Self::default();
        }

        let mut min_x = points[0].x;
        let mut max_x = points[0].x;
        let mut min_y = points[0].y;
        let mut max_y = points[0].y;

        for point in points.iter().skip(1) {
            min_x = min_x.min(point.x);
            max_x = max_x.max(point.x);
            min_y = min_y.min(point.y);
            max_y = max_y.max(point.y);
        }

        Self::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// `sqrt(w² + h²)` spelled out, not `hypot`: the shape fits' thresholds
    /// were tuned on this exact arithmetic, and the two can differ in the last bit.
    pub fn diagonal(&self) -> f32 {
        (self.width * self.width + self.height * self.height).sqrt()
    }

    pub fn inflate(&self, amount: f32) -> Self {
        Self::new(
            self.x - amount,
            self.y - amount,
            self.width + amount * 2.0,
            self.height + amount * 2.0,
        )
    }

    pub fn contains_point(&self, point: Point) -> bool {
        point.x >= self.x
            && point.x <= self.right()
            && point.y >= self.y
            && point.y <= self.bottom()
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x <= other.right()
            && self.right() >= other.x
            && self.y <= other.bottom()
            && self.bottom() >= other.y
    }

    pub fn union(&self, other: &Rect) -> Rect {
        if self.width == 0.0 && self.height == 0.0 {
            return *other;
        }
        if other.width == 0.0 && other.height == 0.0 {
            return *self;
        }

        let min_x = self.x.min(other.x);
        let min_y = self.y.min(other.y);
        let max_x = self.right().max(other.right());
        let max_y = self.bottom().max(other.bottom());
        Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // These clamps are what stands between an out-of-range host float and a
    // resample loop that never terminates, so each branch is pinned: NaN is the
    // one input that silently passes an ordinary `clamp`.
    #[test]
    fn clamps_admit_only_finite_values_in_range() {
        assert_eq!(clamp_coordinate(12.5), 12.5);
        assert_eq!(clamp_coordinate(f32::INFINITY), MAX_COORDINATE);
        assert_eq!(clamp_coordinate(f32::NEG_INFINITY), -MAX_COORDINATE);
        assert_eq!(clamp_coordinate(f32::NAN), 0.0);
        assert_eq!(clamp_coordinate(1.0e30), MAX_COORDINATE);

        assert_eq!(clamp_dimension(4.0, 1.0), 4.0);
        assert_eq!(clamp_dimension(-4.0, 1.0), 1.0);
        assert_eq!(clamp_dimension(f32::NAN, 1.0), 1.0);
        assert_eq!(clamp_dimension(f32::INFINITY, 1.0), 1.0);
        assert_eq!(clamp_dimension(1.0e30, 1.0), MAX_COORDINATE);

        assert_eq!(clamp_ratio(0.5, 0.0, 1.0, 1.0), 0.5);
        assert_eq!(clamp_ratio(9.0, 0.0, 1.0, 1.0), 1.0);
        assert_eq!(clamp_ratio(-9.0, 0.0, 1.0, 1.0), 0.0);
        assert_eq!(clamp_ratio(f32::NAN, 0.0, 1.0, 1.0), 1.0);
    }
}
