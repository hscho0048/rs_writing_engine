use crate::geometry::Point;
use crate::render::ink_path::fountain_nib_half_length;
use crate::render::render_item::RenderItem;
use crate::stroke::stroke::Stroke;
use crate::tool::tool_type::ToolType;

/// Half the drawn width of each segment (points `i` and `i + 1`), for an eraser
/// to reach the visible edge. The style width, but a pencil or fountain pen laid
/// down draws up to three times that.
pub(super) fn segment_half_widths(stroke: &Stroke) -> impl Fn(usize) -> f32 {
    let base = stroke.style.width * 0.5;
    let drawn = (stroke.style.tilt_dynamics_active()
        && matches!(stroke.tool_type, ToolType::Pencil | ToolType::FountainPen))
    .then(|| stroke.tessellation.get_or_fill(|| RenderItem::tessellate(stroke, &stroke.points)));
    let nib = stroke.style.nib_follows_tilt && stroke.tool_type == ToolType::FountainPen;
    let half_width = move |width: f32| match nib {
        // The flat nib's long side.
        true => fountain_nib_half_length(f64::from(base) * 2.0, f64::from(width)) as f32,
        false => width * 0.5,
    };
    move |index| {
        let Some(points) = &drawn else { return base };
        [index, index + 1]
            .into_iter()
            .filter_map(|index| points.get(index))
            .fold(base, |half, point| half.max(half_width(point.width)))
    }
}

pub fn stroke_intersects_circle(stroke: &Stroke, center: Point, radius: f32) -> bool {
    // Typed text is one anchor point under a box of glyphs; its style width is a
    // font size, not ink to pad by.
    if let Some(text) = stroke.text_extent() {
        let dx = (text.x - center.x).max(center.x - text.right()).max(0.0);
        let dy = (text.y - center.y).max(center.y - text.bottom()).max(0.0);
        return dx.hypot(dy) <= radius;
    }
    let effective_radius = radius + stroke.style.width * 0.5;
    let hit_rect = crate::geometry::Rect::new(
        center.x - effective_radius,
        center.y - effective_radius,
        effective_radius * 2.0,
        effective_radius * 2.0,
    );
    if !stroke.bounding_box.intersects(&hit_rect) {
        return false;
    }

    let half_width = segment_half_widths(stroke);
    // For multi-point strokes every point is a segment endpoint and
    // segment_distance_to_point clamps to the endpoints, so the segment pass alone
    // covers all points — the separate O(points) scan is only needed for a lone point.
    match stroke.points.as_slice() {
        [] => false,
        [only] => Point::new(only.x, only.y).distance_to(center) <= radius + half_width(0),
        _ => stroke.points.windows(2).enumerate().any(|(index, pair)| {
            segment_distance_to_point(
                Point::new(pair[0].x, pair[0].y),
                Point::new(pair[1].x, pair[1].y),
                center,
            ) <= radius + half_width(index)
        }),
    }
}

pub fn point_hits_eraser(point: Point, center: Point, radius: f32) -> bool {
    point.distance_to(center) <= radius
}

/// Densify a straight hop between two successive pointer samples into a chain
/// of eraser-radius-scaled sample points, so a fast swipe still catches
/// everything under the segment instead of just its two endpoints. Shared by
/// the stroke/area eraser and scribble-to-erase (`eraser/scribble.rs`), which
/// both sweep an eraser-shaped hit test along a sequence of raw points.
pub fn sample_eraser_path(start: Point, end: Point, radius: f32) -> Vec<Point> {
    let distance = start.distance_to(end);
    if !distance.is_finite() || distance <= f32::EPSILON {
        return vec![end];
    }

    // No further apart than the radius, or a thin eraser would step over ink.
    let step = (radius * 0.6).max(radius.min(2.0));
    // Clamp the sample count so degenerate/garbage coordinates (huge distance or
    // tiny scale) can't drive an unbounded allocation.
    let steps = ((distance / step).ceil().max(1.0) as usize).min(4096);
    (1..=steps)
        .map(|index| {
            let t = index as f32 / steps as f32;
            Point::new(
                start.x + (end.x - start.x) * t,
                start.y + (end.y - start.y) * t,
            )
        })
        .collect()
}

fn segment_distance_to_point(start: Point, end: Point, point: Point) -> f32 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length_squared = dx * dx + dy * dy;
    if length_squared <= f32::EPSILON {
        return start.distance_to(point);
    }

    let t =
        (((point.x - start.x) * dx + (point.y - start.y) * dy) / length_squared).clamp(0.0, 1.0);
    let projected = Point::new(start.x + t * dx, start.y + t * dy);
    projected.distance_to(point)
}
