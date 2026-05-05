#[derive(Clone, Debug)]
pub struct LassoToolOptions {
    pub minimum_inside_ratio: f32,
}

impl Default for LassoToolOptions {
    fn default() -> Self {
        Self {
            minimum_inside_ratio: 0.5,
        }
    }
}
