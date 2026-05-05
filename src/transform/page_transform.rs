use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PageTransform {
    pub rotation_degrees: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}
