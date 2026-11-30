pub mod engine;
pub mod eraser;
pub mod ffi;
pub mod geometry;
pub mod haptics;
pub mod history;
pub mod input;
pub mod pdf;
pub mod render;
pub mod search;
pub mod selection;
pub mod shape;
pub mod storage;
pub mod stroke;
pub mod tool;
pub mod transform;

pub use engine::workspace_engine::{
    PageRenderResult, PageViewRequest, WorkspaceEngine, WorkspaceError, WorkspaceSearchResult,
};
pub use engine::writing_engine::{HandwritingLine, TextConversion, WritingEngine, HANDWRITING_LINE_PREFIX};
pub use input::input_event::{EraserMode, InputEvent, InputEventType, PointerType, StylusButton};
pub use pdf::pdf_export_model::PdfExportOptions;
pub use pdf::pdf_importer::{
    import_pdf_document, import_pdf_document_with_pages, PdfImportError, PdfImportOptions,
    PdfPageGeometry,
};
pub use pdf::pdf_text_extractor::{extract_pdf_page_text, extract_pdf_pages_text};
pub use pdf::pdf_writer::PdfExportError;
pub use render::render_packet::RenderPacket;
pub use search::ocr_result::OcrResult;
pub use search::search_index::{SearchQuery, SearchResult};
pub use storage::document_data::{AudioRecording, DocumentData};
pub use stroke::stroke_style::StrokeStyle;
pub use tool::tool_type::ToolType;
