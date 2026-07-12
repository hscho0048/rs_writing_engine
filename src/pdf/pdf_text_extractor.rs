mod content_scanner;
mod extraction;
mod object_parser;
mod string_decoder;

pub use extraction::{extract_pdf_page_text, extract_pdf_text_pages};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfPageText {
    pub page_number: usize,
    pub text: String,
}

#[derive(Clone, Debug)]
struct RawPdfObject {
    number: u32,
    generation: u16,
    start: usize,
    body: Vec<u8>,
}

#[derive(Clone, Debug)]
enum ContentToken {
    Word(String),
    Literal(Vec<u8>),
    Hex(Vec<u8>),
    ArrayText(String),
}

#[cfg(test)]
mod tests;
