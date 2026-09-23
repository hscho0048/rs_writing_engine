//! OCR results and handwriting search on the engine. Split out of pointer_handlers.rs.
use super::constructors::PDF_TEXT_BLOCK_ID;
use super::WritingEngine;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::{SearchIndex, SearchQuery, SearchResult};

impl WritingEngine {
    pub fn apply_ocr_result(&mut self, result: OcrResult) {
        self.search_index.apply_ocr_result(result);
        self.mirror_search_index_into_document();
    }

    pub fn apply_ocr_results(&mut self, results: impl IntoIterator<Item = OcrResult>) {
        self.search_index.apply_ocr_results(results);
        self.mirror_search_index_into_document();
    }

    /// The saved document is the only thing that reaches disk, so every OCR write
    /// mirrors the live index into it. Done here rather than at save time so the
    /// document is always the current truth, whoever serializes it.
    fn mirror_search_index_into_document(&mut self) {
        // `pdf_text` entries are re-derived from `page.pdf_text` on every load, so
        // persisting them would store the PDF text twice and let the stale copy
        // shadow a later edit to the page's own text.
        self.current_document.search_blocks = self
            .search_index
            .entries
            .iter()
            .filter(|entry| entry.block_id != PDF_TEXT_BLOCK_ID)
            .cloned()
            .collect();
    }

    pub fn search_handwriting(&self, text: &str) -> Vec<SearchResult> {
        self.search_index.search_text(text)
    }

    pub fn search_handwriting_with_query(&self, query: SearchQuery) -> Vec<SearchResult> {
        self.search_index.search(&query)
    }

    pub fn search_index(&self) -> &SearchIndex {
        &self.search_index
    }

    pub fn search_index_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&self.search_index)
    }
}
