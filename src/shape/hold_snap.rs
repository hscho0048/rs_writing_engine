// hold_snap.rs — Workstream C: hold the pen still at the end of an ink stroke
// to snap it to a line, rectangle or ellipse. Pure state; the engine drives it
// from `handle_writing_event` (see docs/superpowers/specs/2026-09-hold-snap-design.md).
use crate::geometry::{Point, Rect};
use crate::stroke::stroke_point::StrokePoint;

use super::shape_fit::{
    ellipse_outline_points, fit_ellipse, fit_polygon, fit_shape, polygon_outline_points,
    rectangle_outline_points,
};
use super::shape_model::ShapeType;

/// Same value as the shape tool's gate, held separately so the two can diverge.
pub const HOLD_SNAP_CONFIDENCE: f32 = 0.82;
/// "Still" = within this many page units of the anchor.
pub const HOLD_STILL_RADIUS: f32 = 2.0;
/// Travel gate: a stroke whose raw bbox diagonal is under 8x the still radius
/// (a held dot, a pen resting at pen-down) never snaps.
pub const HOLD_SNAP_MIN_DIAGONAL: f32 = 16.0;

/// Per-stroke hold tracker, reset at pen-down.
///
/// `snapped` is what the stroke should be (the outline, once a hold fits);
/// `shown` is what the host is displaying (the snapped shape vs raw ink). They
/// only change together on an event whose packet the host will render, so a
/// snap or cancel that lands on a suppressed sample is sent on the next one.
#[derive(Clone, Debug, Default)]
pub struct HoldSnap {
    pub anchor: Point,
    pub anchor_ts: u64,
    pub snapped: Option<Vec<StrokePoint>>,
    pub shown: bool,
    /// A fit was attempted at this anchor. Cleared on re-anchor, so a resting
    /// pen costs one fit (three models, O(n) each) instead of one per sample.
    pub tried: bool,
}

impl HoldSnap {
    pub fn new(anchor: Point, anchor_ts: u64) -> Self {
        Self {
            anchor,
            anchor_ts,
            ..Self::default()
        }
    }

    /// Feed one move/up sample. Moving away re-anchors and cancels a snap;
    /// staying still for `hold_ms` fits `stroke` (the raw points so far).
    pub fn track(&mut self, at: Point, ts: u64, hold_ms: u64, stroke: &[StrokePoint]) {
        if at.distance_to(self.anchor) >= HOLD_STILL_RADIUS {
            self.anchor = at;
            self.anchor_ts = ts;
            self.snapped = None;
            self.tried = false;
        } else if !self.tried && ts.saturating_sub(self.anchor_ts) >= hold_ms {
            self.tried = true;
            self.snapped = snap_shape_points(stroke, ts);
        }
    }
}

/// Best of line, rectangle (both from `fit_shape`) and ellipse, if it clears
/// `HOLD_SNAP_CONFIDENCE`. A line snaps to the raw first/last points.
pub fn snap_shape_points(points: &[StrokePoint], ts: u64) -> Option<Vec<StrokePoint>> {
    let bounds = Rect::from_points(
        &points
            .iter()
            .map(|p| Point::new(p.x, p.y))
            .collect::<Vec<_>>(),
    );
    if bounds.width.hypot(bounds.height) < HOLD_SNAP_MIN_DIAGONAL {
        return None;
    }
    let best = [fit_shape(points), fit_ellipse(points), fit_polygon(points)]
        .into_iter()
        .flatten()
        .filter(|model| model.confidence >= HOLD_SNAP_CONFIDENCE)
        .max_by(|a, b| a.confidence.total_cmp(&b.confidence))?;
    Some(match best.shape_type {
        ShapeType::Line => vec![points[0].clone(), points[points.len() - 1].clone()],
        ShapeType::Rectangle => rectangle_outline_points(best.bounding_box, ts),
        ShapeType::Ellipse => ellipse_outline_points(best.bounding_box, ts),
        ShapeType::Triangle | ShapeType::Pentagon | ShapeType::Hexagon | ShapeType::Star => {
            polygon_outline_points(points, ts)?
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(n: usize) -> Vec<StrokePoint> {
        (0..n)
            .map(|i| StrokePoint::new(i as f32 * 4.0, 0.0, i as u64 * 4))
            .collect()
    }

    #[test]
    fn a_still_hold_snaps_only_after_hold_ms() {
        let stroke = line(20);
        let mut hold = HoldSnap::new(Point::new(76.0, 0.0), 100);
        hold.track(Point::new(76.5, 0.5), 499, 400, &stroke);
        assert!(hold.snapped.is_none());
        hold.track(Point::new(76.5, 0.5), 500, 400, &stroke);
        assert_eq!(hold.snapped.as_ref().map(Vec::len), Some(2));
    }

    /// A 1500-point scrawl no fitter accepts (the hot-path bench's stroke).
    fn unfittable() -> Vec<StrokePoint> {
        (0..1500)
            .map(|i| {
                let t = i as f32 * 0.02;
                StrokePoint::new(300.0 + t.sin() * 80.0 + t * 3.0, 300.0 + (t * 1.7).cos() * 60.0, i as u64 * 4)
            })
            .collect()
    }

    // W8: a resting pen fits once. A failed fit is not retried until the pen
    // moves (re-anchors) — the stroke it would retry on has only gained points
    // within HOLD_STILL_RADIUS of the anchor.
    #[test]
    fn a_failed_fit_is_not_retried_while_the_pen_rests_but_is_after_it_moves() {
        let scrawl = unfittable();
        let end = Point::new(scrawl[1499].x, scrawl[1499].y);
        let mut hold = HoldSnap::new(end, 0);
        hold.track(end, 400, 400, &scrawl);
        assert!(hold.tried && hold.snapped.is_none());
        // A fittable stroke now, but the pen has not moved: no re-fit.
        hold.track(end, 800, 400, &line(20));
        assert!(hold.snapped.is_none());
        // Moving re-anchors and clears `tried`; resting again fits.
        let moved = Point::new(76.0, 0.0);
        hold.track(moved, 900, 400, &line(20));
        assert!(!hold.tried && hold.snapped.is_none());
        hold.track(moved, 1_300, 400, &line(20));
        assert_eq!(hold.snapped.as_ref().map(Vec::len), Some(2));
    }

    #[test]
    fn moving_two_units_cancels_and_reanchors() {
        let stroke = line(20);
        let mut hold = HoldSnap::new(Point::new(76.0, 0.0), 0);
        hold.track(Point::new(76.0, 0.0), 400, 400, &stroke);
        assert!(hold.snapped.is_some());
        hold.track(Point::new(78.0, 0.0), 404, 400, &stroke);
        assert!(hold.snapped.is_none());
        assert_eq!((hold.anchor, hold.anchor_ts), (Point::new(78.0, 0.0), 404));
    }

    #[test]
    fn a_scrawl_does_not_snap() {
        let stroke: Vec<StrokePoint> = [
            (0.0, 0.0),
            (50.0, 60.0),
            (100.0, 0.0),
            (50.0, -60.0),
            (90.0, 30.0),
        ]
        .iter()
        .map(|&(x, y)| StrokePoint::new(x, y, 0))
        .collect();
        assert!(snap_shape_points(&stroke, 0).is_none());
    }

    #[test]
    fn a_stroke_under_the_travel_gate_does_not_snap() {
        // A 15-unit straight line: a perfect fit, but under HOLD_SNAP_MIN_DIAGONAL.
        let short: Vec<StrokePoint> = (0..6)
            .map(|i| StrokePoint::new(i as f32 * 3.0, 0.0, i as u64 * 4))
            .collect();
        assert!(snap_shape_points(&short, 0).is_none());
        assert!(snap_shape_points(&line(5), 0).is_some()); // 16 units
    }
}
