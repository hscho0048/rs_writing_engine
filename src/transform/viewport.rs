use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
}

impl Viewport {
    pub fn normalized(self) -> Self {
        // `scale <= 0.0` does NOT catch NaN/inf (NaN compares false), which would
        // poison every coordinate transform with NaN. Require a finite, positive
        // scale and finite offsets.
        Self {
            scale: if self.scale.is_finite() && self.scale > 0.0 {
                self.scale
            } else {
                1.0
            },
            offset_x: if self.offset_x.is_finite() {
                self.offset_x
            } else {
                0.0
            },
            offset_y: if self.offset_y.is_finite() {
                self.offset_y
            } else {
                0.0
            },
        }
    }
}
