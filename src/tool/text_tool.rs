#[derive(Clone, Debug)]
pub struct TextToolOptions {
    pub default_font_size: f32,
    pub default_color: String,
}

impl Default for TextToolOptions {
    fn default() -> Self {
        Self {
            default_font_size: 16.0,
            default_color: "#000000".to_string(),
        }
    }
}
