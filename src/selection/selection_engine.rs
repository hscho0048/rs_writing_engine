use serde::{Deserialize, Serialize};

use crate::geometry::Point;
use crate::storage::page_data::PageData;
use crate::stroke::stroke::Stroke;

use super::lasso_selection::LassoPath;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SelectionState {
    pub selected_stroke_ids: Vec<String>,
}

pub fn select_by_lasso(page: &PageData, lasso: &LassoPath) -> SelectionState {
    let lasso_bounds = lasso.bounding_box();
    // Reuse the per-page spatial index (#8): gather strokes near the lasso bounds
    // instead of scanning every stroke, then keep the existing exact bbox + lasso
    // hit test on that subset (the index is a coarse superset, so the result is
    // identical to the full scan, in the same z-order).
    let selected_stroke_ids = page
        .strokes_in_region(&lasso_bounds)
        .into_iter()
        .filter(|stroke| {
            stroke.hit_bounds().intersects(&lasso_bounds) && stroke_hits_lasso(stroke, lasso)
        })
        .map(|stroke| stroke.stroke_id.clone())
        .collect();
    SelectionState {
        selected_stroke_ids,
    }
}

fn stroke_hits_lasso(stroke: &Stroke, lasso: &LassoPath) -> bool {
    if lasso.points.len() < 3 || stroke.points.is_empty() {
        return false;
    }

    if let Some(text) = stroke.text_extent() {
        let corners = [
            Point::new(text.x, text.y),
            Point::new(text.right(), text.y),
            Point::new(text.right(), text.bottom()),
            Point::new(text.x, text.bottom()),
        ];
        return corners.iter().any(|corner| lasso.contains_point(*corner))
            || lasso.points.iter().any(|point| text.contains_point(*point))
            || closed_lasso_segments(&corners).any(|(a, b)| {
                closed_lasso_segments(&lasso.points)
                    .any(|(c, d)| segments_intersect(a, b, c, d))
            });
    }

    if stroke
        .points
        .iter()
        .any(|point| lasso.contains_point(Point::new(point.x, point.y)))
    {
        return true;
    }

    stroke.points.windows(2).any(|stroke_segment| {
        let stroke_a = Point::new(stroke_segment[0].x, stroke_segment[0].y);
        let stroke_b = Point::new(stroke_segment[1].x, stroke_segment[1].y);
        closed_lasso_segments(&lasso.points)
            .any(|(lasso_a, lasso_b)| segments_intersect(stroke_a, stroke_b, lasso_a, lasso_b))
    })
}

fn closed_lasso_segments(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    points
        .windows(2)
        .map(|pair| (pair[0], pair[1]))
        .chain(std::iter::once((points[points.len() - 1], points[0])))
}

fn segments_intersect(a: Point, b: Point, c: Point, d: Point) -> bool {
    let ab_c = orientation(a, b, c);
    let ab_d = orientation(a, b, d);
    let cd_a = orientation(c, d, a);
    let cd_b = orientation(c, d, b);

    if ab_c == 0.0 && point_on_segment(a, c, b) {
        return true;
    }
    if ab_d == 0.0 && point_on_segment(a, d, b) {
        return true;
    }
    if cd_a == 0.0 && point_on_segment(c, a, d) {
        return true;
    }
    if cd_b == 0.0 && point_on_segment(c, b, d) {
        return true;
    }

    (ab_c > 0.0) != (ab_d > 0.0) && (cd_a > 0.0) != (cd_b > 0.0)
}

fn orientation(a: Point, b: Point, c: Point) -> f32 {
    let cross = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if cross.abs() < 0.0001 {
        0.0
    } else {
        cross
    }
}

fn point_on_segment(a: Point, point: Point, b: Point) -> bool {
    point.x >= a.x.min(b.x) - 0.0001
        && point.x <= a.x.max(b.x) + 0.0001
        && point.y >= a.y.min(b.y) - 0.0001
        && point.y <= a.y.max(b.y) + 0.0001
}
