#[derive(Clone, Debug)]
pub struct ShapeToolOptions {
    pub auto_normalize: bool,
    pub confidence_threshold: f32,
}

impl Default for ShapeToolOptions {
    fn default() -> Self {
        Self {
            auto_normalize: false,
            confidence_threshold: 0.82,
        }
    }
}
