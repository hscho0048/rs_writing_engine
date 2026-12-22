//! OCR results and handwriting search on the engine. Split out of pointer_handlers.rs.
use std::collections::{HashMap, HashSet};

use super::constructors::PDF_TEXT_BLOCK_ID;
use super::WritingEngine;
use crate::search::handwriting_index::HandwritingIndexEntry;
use crate::search::ocr_result::OcrResult;
use crate::search::search_index::{
    search_entries, SearchIndex, SearchQuery, SearchResult, TEXT_BOX_BLOCK_PREFIX,
};
use crate::storage::document_data::DocumentData;
use crate::tool::tool_type::ToolType;

impl WritingEngine {
    pub fn apply_ocr_result(&mut self, result: OcrResult) {
        self.store_keeping_hidden_corrections(|index| index.apply_ocr_result(result));
    }

    pub fn apply_ocr_results(&mut self, results: impl IntoIterator<Item = OcrResult>) {
        self.store_keeping_hidden_corrections(|index| index.apply_ocr_results(results));
    }

    /// Runs `store` with the hidden corrections out of its reach, then mirrors the
    /// index. A correction whose ink is partly erased is not dead (undo brings the
    /// ink back), so a new guess sharing its strokes or block id must not replace
    /// it. A new correction of the same ink does.
    pub(super) fn store_keeping_hidden_corrections(&mut self, store: impl FnOnce(&mut SearchIndex)) {
        let pages = stroke_ids_by_page(&self.current_document, &self.search_index.entries);
        let (hidden, visible): (Vec<_>, Vec<_>) = std::mem::take(&mut self.search_index.entries)
            .into_iter()
            .partition(|entry| {
                is_correction(entry) && entry_is_stale(entry, pages.get(entry.page_id.as_str()))
            });
        self.search_index.entries = visible;
        store(&mut self.search_index);
        for mut entry in hidden {
            let same_page = || self.search_index.entries.iter().filter(|other| other.page_id == entry.page_id);
            if same_page().any(|other| {
                is_correction(other) && other.stroke_ids.iter().any(|id| entry.stroke_ids.contains(id))
            }) {
                continue;
            }
            if same_page().any(|other| other.block_id == entry.block_id) {
                entry.block_id = format!("{}~{}", entry.block_id, entry.stroke_ids[0]);
            }
            self.search_index.entries.push(entry);
        }
        self.mirror_search_index_into_document();
    }

    /// The saved document is the only thing that reaches disk, so every OCR write
    /// mirrors the live index into it. Done here rather than at save time so the
    /// document is always the current truth, whoever serializes it.
    pub(super) fn mirror_search_index_into_document(&mut self) {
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

    /// Searches the index entries still backed by ink plus the typed text boxes.
    /// Every search path (in-note, open notes in the library) comes through here.
    pub fn search_handwriting_with_query(&self, query: SearchQuery) -> Vec<SearchResult> {
        let text_boxes = text_box_entries(&self.current_document);
        search_entries(
            backed_entries(&self.current_document, &self.search_index.entries)
                .into_iter()
                .chain(&text_boxes),
            &query,
        )
    }

    pub fn search_index(&self) -> &SearchIndex {
        &self.search_index
    }

    /// The index as the OCR panel reads it: only entries still backed by ink.
    pub fn search_index_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&SearchIndex {
            entries: backed_entries(&self.current_document, &self.search_index.entries)
                .into_iter()
                .cloned()
                .collect(),
        })
    }

    /// The index entries a PDF export may write as hidden text. Not the PDF's
    /// own text: the export lays the source PDF under the ink, text layer and
    /// all, so writing it again would double every hit in a PDF reader.
    pub(super) fn export_search_entries(&self) -> Vec<HandwritingIndexEntry> {
        backed_entries(&self.current_document, &self.search_index.entries)
            .into_iter()
            .filter(|entry| entry.block_id != PDF_TEXT_BLOCK_ID && !entry.text.trim().is_empty())
            .cloned()
            .collect()
    }

    /// What library search reads for a CLOSED note: its index as `from_document`
    /// would build it, minus unbacked entries, plus its typed text boxes. Cached
    /// per file revision, so the text boxes are as fresh as the file.
    pub fn library_search_index(document: &DocumentData) -> SearchIndex {
        let index = Self::search_index_for_document(document);
        let mut entries: Vec<HandwritingIndexEntry> =
            backed_entries(document, &index.entries).into_iter().cloned().collect();
        entries.extend(text_box_entries(document));
        SearchIndex { entries }
    }
}

/// A line a person corrected in the OCR panel, as opposed to a model's guess.
pub(super) fn is_correction(entry: &HandwritingIndexEntry) -> bool {
    entry.confidence >= 1.0 && !entry.stroke_ids.is_empty()
}

/// Whether `entry` names ink that is gone: a block whose page no longer exists,
/// or an OCR line any of whose strokes was erased, split (the pieces get new
/// ids) or converted to text. A model's guess is then dropped, the next
/// recognition writes a fresh one; a correction is only hidden until reload,
/// because undo can bring its ink back.
/// Called with the page's stroke ids; `None` = the page does not exist.
pub(super) fn entry_is_stale(entry: &HandwritingIndexEntry, page_stroke_ids: Option<&HashSet<&str>>) -> bool {
    match page_stroke_ids {
        None => true,
        Some(ids) => entry.stroke_ids.iter().any(|id| !ids.contains(id.as_str())),
    }
}

/// Page id -> stroke ids, for the pages `entries` point at.
pub(super) fn stroke_ids_by_page<'a>(
    document: &'a DocumentData,
    entries: &[HandwritingIndexEntry],
) -> HashMap<&'a str, HashSet<&'a str>> {
    let wanted: HashSet<&str> = entries.iter().map(|entry| entry.page_id.as_str()).collect();
    document
        .pages
        .iter()
        .filter(|page| wanted.contains(page.page_id.as_str()))
        .map(|page| {
            let ids = page.strokes.iter().map(|stroke| stroke.stroke_id.as_str()).collect();
            (page.page_id.as_str(), ids)
        })
        .collect()
}

/// `entries` minus stale ones (see [`entry_is_stale`]) and minus those on
/// soft-deleted pages, which are hidden rather than dropped so a restored page
/// is searchable again.
// ponytail: rebuilds the stroke-id sets per call (one pass over the indexed
// pages' strokes per search keystroke); keep them on the engine if that shows up.
fn backed_entries<'a>(
    document: &DocumentData,
    entries: &'a [HandwritingIndexEntry],
) -> Vec<&'a HandwritingIndexEntry> {
    let pages = stroke_ids_by_page(document, entries);
    let deleted: HashSet<&str> = document
        .pages
        .iter()
        .filter(|page| page.is_deleted)
        .map(|page| page.page_id.as_str())
        .collect();
    entries
        .iter()
        .filter(|entry| !deleted.contains(entry.page_id.as_str()))
        .filter(|entry| !entry_is_stale(entry, pages.get(entry.page_id.as_str())))
        .collect()
}

/// One search entry per non-empty typed text box on a live page.
fn text_box_entries(document: &DocumentData) -> Vec<HandwritingIndexEntry> {
    document
        .pages
        .iter()
        .filter(|page| !page.is_deleted)
        .flat_map(|page| page.strokes.iter())
        .filter(|stroke| matches!(stroke.tool_type, ToolType::Text))
        .filter_map(|stroke| {
            let text = stroke.text.as_deref()?.trim();
            (!text.is_empty()).then(|| HandwritingIndexEntry {
                page_id: stroke.page_id.clone(),
                block_id: format!("{TEXT_BOX_BLOCK_PREFIX}{}", stroke.stroke_id),
                text: text.to_string(),
                confidence: 1.0,
                bbox: stroke.bounding_box,
                stroke_ids: vec![stroke.stroke_id.clone()],
                folded: Default::default(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::geometry::Rect;
    use crate::search::ocr_result::OcrResult;
    use crate::search::search_index::SearchQuery;
    use crate::storage::document_data::DocumentData;
    use crate::stroke::stroke::Stroke;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::stroke::stroke_style::StrokeStyle;
    use crate::tool::tool_type::ToolType;
    use crate::WritingEngine;

    fn stroke(id: &str, page_id: &str, tool: ToolType) -> Stroke {
        Stroke::new(
            id.into(),
            page_id.into(),
            tool,
            StrokeStyle::pen("#111111", 2.0),
            vec![StrokePoint::new(0.0, 0.0, 1), StrokePoint::new(10.0, 0.0, 2)],
            1,
        )
    }

    fn engine_with_ocr_line() -> (WritingEngine, String) {
        let mut document = DocumentData::new("d", "d", 720.0, 960.0);
        let page_id = document.pages[0].page_id.clone();
        document.pages[0].add_stroke(stroke("s1", &page_id, ToolType::Pen));
        document.pages[0].add_stroke(stroke("s2", &page_id, ToolType::Pen));
        let mut engine = WritingEngine::from_document(document);
        engine.apply_ocr_result(OcrResult {
            page_id: page_id.clone(),
            block_id: "local_ai_line_0".into(),
            text: "lecture notes".into(),
            confidence: 0.9,
            bbox: Rect::new(0.0, 0.0, 10.0, 2.0),
            stroke_ids: vec!["s1".into(), "s2".into()],
        });
        (engine, page_id)
    }

    fn hits(engine: &WritingEngine, text: &str) -> usize {
        engine.search_handwriting_with_query(SearchQuery::new(text)).len()
    }

    /// Erasing any stroke of a recognized line takes the line out of search,
    /// the OCR panel's index and the PDF export — and a reload drops it for good.
    #[test]
    fn an_erased_stroke_takes_its_line_out_of_search() {
        let (mut engine, page_id) = engine_with_ocr_line();
        assert_eq!(hits(&engine, "lecture"), 1);

        engine.document_mut().get_page_mut(&page_id).unwrap().remove_stroke("s2");
        assert_eq!(hits(&engine, "lecture"), 0);
        assert!(!engine.search_index_json().unwrap().contains("lecture"));
        assert!(engine.export_search_entries().is_empty());

        let reloaded = WritingEngine::from_document(engine.document().clone());
        assert!(reloaded.search_index().entries.is_empty());
    }

    /// A soft-deleted page hides its lines; restoring the page brings them back.
    #[test]
    fn a_deleted_page_hides_its_lines_until_restored() {
        let (mut engine, page_id) = engine_with_ocr_line();
        engine.add_page("page_002", 720.0, 960.0);
        assert_eq!(engine.soft_delete_pages(std::slice::from_ref(&page_id)), 1);
        assert_eq!(hits(&engine, "lecture"), 0);
        assert!(engine.restore_page(&page_id));
        assert_eq!(hits(&engine, "lecture"), 1);
    }

    /// Typed text boxes are searched straight off the page: an edit is found at
    /// once, and nothing about them is stored in the index.
    #[test]
    fn typed_text_boxes_are_searched_without_being_indexed() {
        let (mut engine, page_id) = engine_with_ocr_line();
        let mut text_box = stroke("t1", &page_id, ToolType::Text);
        text_box.text = Some("Quarterly budget".into());
        engine.document_mut().get_page_mut(&page_id).unwrap().add_stroke(text_box);

        let results = engine.search_handwriting_with_query(SearchQuery::new("budget"));
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].stroke_ids, vec!["t1".to_string()]);
        assert!(engine.document().search_blocks.iter().all(|block| !block.text.contains("budget")));
        assert_eq!(WritingEngine::library_search_index(engine.document()).search(&SearchQuery::new("budget")).len(), 1);

        engine.document_mut().get_page_mut(&page_id).unwrap().strokes.last_mut().unwrap().text = Some("Annual plan".into());
        assert_eq!(hits(&engine, "budget"), 0);
        assert_eq!(hits(&engine, "annual"), 1);
    }
}
