use serde::{Deserialize, Serialize};

use crate::geometry::{Point, Rect};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LassoPath {
    pub points: Vec<Point>,
}

impl LassoPath {
    pub fn bounding_box(&self) -> Rect {
        Rect::from_points(&self.points)
    }

    pub fn contains_point(&self, point: Point) -> bool {
        if self.points.len() < 3 {
            return false;
        }

        let mut inside = false;
        let mut previous = self.points[self.points.len() - 1];
        for current in &self.points {
            let intersects = ((current.y > point.y) != (previous.y > point.y))
                && (point.x
                    < (previous.x - current.x) * (point.y - current.y)
                        / ((previous.y - current.y).max(f32::EPSILON))
                        + current.x);
            if intersects {
                inside = !inside;
            }
            previous = *current;
        }
        inside
    }
}
