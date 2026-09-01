use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PdfExportOptions {
    pub title: Option<String>,
    pub include_background: bool,
    pub include_writing: bool,
    pub include_highlighter: bool,
    pub include_ocr_text: bool,
    pub include_annotations: bool,
    /// Frontend page-template id (grid / lined / eng / …). Drawn as vector lines
    /// when `include_background` is on. `None` (or a PDF-backed doc's `pdf`) draws
    /// no template. serde-defaults so older callers deserialize unchanged.
    #[serde(default)]
    pub template: Option<String>,
    /// 1-based visible page numbers to export (among non-deleted pages), for a
    /// page-range export. `None` exports every page. serde-defaults for old callers.
    #[serde(default)]
    pub pages: Option<Vec<u32>>,
}

impl Default for PdfExportOptions {
    fn default() -> Self {
        Self {
            title: None,
            include_background: true,
            include_writing: true,
            include_highlighter: true,
            include_ocr_text: true,
            include_annotations: true,
            template: None,
            pages: None,
        }
    }
}
