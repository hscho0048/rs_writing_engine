use std::collections::HashMap;
use std::io::Read;

use flate2::read::ZlibDecoder;

use super::pdf_importer::find_bytes;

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

include!("pdf_text_extractor/extraction.rs");
include!("pdf_text_extractor/object_parser.rs");
include!("pdf_text_extractor/content_scanner.rs");
include!("pdf_text_extractor/string_decoder.rs");
include!("pdf_text_extractor/tests.rs");
