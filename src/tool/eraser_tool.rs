#[derive(Clone, Debug)]
pub struct EraserToolOptions {
    pub size: f32,
    pub erase_highlighter: bool,
    pub erase_pen: bool,
    pub erase_selected_only: bool,
}

impl Default for EraserToolOptions {
    fn default() -> Self {
        Self {
            size: 24.0,
            erase_highlighter: true,
            erase_pen: true,
            erase_selected_only: false,
        }
    }
}
