//! Line-level handwriting indexing (plan S2/S3). The host recognizes one line
//! at a time on a background thread; the engine only says which line is next
//! and stores what came back.
//!
//! The rule is coverage: a handwriting stroke is indexed when some live index
//! entry on its page names it. A line with any uncovered stroke — newly
//! written, or left over after an erase made its old entry stale — is the next
//! to recognize, and storing it replaces every entry sharing one of its
//! strokes. Lines the user corrected in the OCR panel cover their strokes, so
//! they are only re-read once their ink changes.
use std::collections::HashSet;

use serde::Serialize;

use super::search_ops::{entry_is_stale, is_correction};
use super::WritingEngine;
use crate::geometry::Rect;
use crate::search::handwriting_index::HandwritingIndexEntry;
use crate::search::ink_lines::{group_ink_lines, is_handwriting, InkLine, LINE_PADDING};
use crate::storage::page_data::PageData;

/// Block id prefix of the lines this indexer writes: `hw_line_<first stroke id>`.
pub const HANDWRITING_LINE_PREFIX: &str = "hw_line_";
/// The recognizer reports no confidence; between a raw model guess and a line a
/// person corrected (1.0).
pub const HANDWRITING_LINE_CONFIDENCE: f32 = 0.7;

/// One line to recognize: its strokes' points in reading order.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HandwritingLine {
    pub page_id: String,
    pub stroke_ids: Vec<String>,
    pub bbox: Rect,
    /// Per stroke, its points as (x, y) page units, in `stroke_ids` order.
    #[serde(skip)]
    pub strokes: Vec<Vec<(f32, f32)>>,
}

impl WritingEngine {
    /// Ids of the pages that are not soft-deleted, in page order.
    pub fn live_page_ids(&self) -> Vec<String> {
        self.current_document
            .pages
            .iter()
            .filter(|page| !page.is_deleted)
            .map(|page| page.page_id.clone())
            .collect()
    }

    /// The topmost line of `page_id` holding a handwriting stroke no index entry
    /// covers, or `None` when the page is fully indexed (or deleted / unknown).
    /// Tidies the page's entries on the way: stale ones are dropped and the rest
    /// get their box re-fitted to their strokes, which may have been moved.
    pub fn next_unindexed_handwriting_line(&mut self, page_id: &str) -> Option<HandwritingLine> {
        self.tidy_page_entries(page_id);
        let page = self.live_page(page_id)?;
        let present: HashSet<&str> = page.strokes.iter().map(|stroke| stroke.stroke_id.as_str()).collect();
        let covered: HashSet<&str> = self
            .search_index
            .entries
            .iter()
            // A hidden (stale) correction covers nothing.
            .filter(|entry| entry.page_id == page_id && !entry_is_stale(entry, Some(&present)))
            .flat_map(|entry| entry.stroke_ids.iter().map(String::as_str))
            .collect();
        group_ink_lines(&page.strokes)
            .into_iter()
            .find(|line| {
                line.stroke_indices
                    .iter()
                    .any(|&index| !covered.contains(page.strokes[index].stroke_id.as_str()))
            })
            .map(|line| handwriting_line(page, &line))
    }

    /// The handwriting lines formed by `stroke_ids` alone (lasso → text). Other
    /// strokes on the page do not join them; non-handwriting ids are ignored.
    pub fn handwriting_lines_of(&self, page_id: &str, stroke_ids: &[String]) -> Vec<HandwritingLine> {
        let Some(page) = self.live_page(page_id) else {
            return Vec::new();
        };
        let wanted: HashSet<&str> = stroke_ids.iter().map(String::as_str).collect();
        let selected: Vec<_> = page
            .strokes
            .iter()
            .filter(|stroke| wanted.contains(stroke.stroke_id.as_str()))
            .cloned()
            .collect();
        let mut subset = PageData::new(page.page_id.clone(), page.width, page.height);
        subset.strokes = selected;
        group_ink_lines(&subset.strokes)
            .iter()
            .map(|line| handwriting_line(&subset, line))
            .collect()
    }

    /// Store `text` as the index entry of `line`. Refused (false) when any of
    /// its strokes is gone — the line changed while it was being read, and the
    /// next pass reads it again. Empty text is stored too, as a "read, nothing
    /// there" marker, so a doodle is not re-read forever.
    pub fn apply_handwriting_line(&mut self, line: &HandwritingLine, text: &str) -> bool {
        let Some(page) = self.live_page(&line.page_id) else {
            return false;
        };
        let present: HashSet<&str> = page.strokes.iter().map(|stroke| stroke.stroke_id.as_str()).collect();
        if line.stroke_ids.is_empty() || !line.stroke_ids.iter().all(|id| present.contains(id.as_str())) {
            return false;
        }
        let entry = HandwritingIndexEntry {
            page_id: line.page_id.clone(),
            block_id: format!("{HANDWRITING_LINE_PREFIX}{}", line.stroke_ids[0]),
            text: text.trim().to_string(),
            confidence: HANDWRITING_LINE_CONFIDENCE,
            bbox: line.bbox,
            stroke_ids: line.stroke_ids.clone(),
            folded: Default::default(),
        };
        self.store_keeping_hidden_corrections(|index| index.put_stroke_entry(entry));
        true
    }

    /// Forget every line the background indexer wrote, so it reads them all
    /// again — after the recognizer or its language changed. Lines corrected in
    /// the OCR panel stay. Returns how many were dropped.
    pub fn clear_handwriting_lines(&mut self) -> usize {
        let before = self.search_index.entries.len();
        self.search_index
            .entries
            .retain(|entry| !entry.block_id.starts_with(HANDWRITING_LINE_PREFIX));
        let dropped = before - self.search_index.entries.len();
        if dropped > 0 {
            self.mirror_search_index_into_document();
        }
        dropped
    }

    fn live_page(&self, page_id: &str) -> Option<&PageData> {
        self.current_document
            .pages
            .iter()
            .find(|page| page.page_id == page_id && !page.is_deleted)
    }

    fn tidy_page_entries(&mut self, page_id: &str) {
        // Field borrows, not `self.live_page`: the entries are rebuilt below.
        let Some(page) = self
            .current_document
            .pages
            .iter()
            .find(|page| page.page_id == page_id && !page.is_deleted)
        else {
            return;
        };
        let page_ids: HashSet<&str> = page.strokes.iter().map(|stroke| stroke.stroke_id.as_str()).collect();
        let ids = Some(&page_ids);
        let mut changed = false;
        let mut kept = Vec::with_capacity(self.search_index.entries.len());
        for mut entry in std::mem::take(&mut self.search_index.entries) {
            if entry.page_id != page_id || entry.stroke_ids.is_empty() {
                kept.push(entry);
                continue;
            }
            if entry_is_stale(&entry, ids) {
                // A correction waits for an undo to bring its ink back.
                if is_correction(&entry) {
                    kept.push(entry);
                } else {
                    changed = true;
                }
                continue;
            }
            let fitted = fitted_bbox(page, &entry.stroke_ids);
            if fitted.is_some_and(|bbox| bbox != entry.bbox) {
                entry.bbox = fitted.unwrap();
                changed = true;
            }
            kept.push(entry);
        }
        // A correction whose ink is back wins over what was read in between.
        let corrected: HashSet<String> = kept
            .iter()
            .filter(|entry| entry.page_id == page_id && is_correction(entry) && !entry_is_stale(entry, ids))
            .flat_map(|entry| entry.stroke_ids.iter().cloned())
            .collect();
        let before = kept.len();
        kept.retain(|entry| {
            entry.page_id != page_id
                || is_correction(entry)
                || !entry.stroke_ids.iter().any(|id| corrected.contains(id))
        });
        changed |= kept.len() != before;
        self.search_index.entries = kept;
        if changed {
            self.mirror_search_index_into_document();
        }
    }
}

fn handwriting_line(page: &PageData, line: &InkLine) -> HandwritingLine {
    HandwritingLine {
        page_id: page.page_id.clone(),
        stroke_ids: line.stroke_indices.iter().map(|&index| page.strokes[index].stroke_id.clone()).collect(),
        bbox: line.bbox,
        strokes: line
            .stroke_indices
            .iter()
            .map(|&index| page.strokes[index].points.iter().map(|point| (point.x, point.y)).collect())
            .collect(),
    }
}

/// The padded union of the named handwriting strokes' boxes.
fn fitted_bbox(page: &PageData, stroke_ids: &[String]) -> Option<Rect> {
    let wanted: HashSet<&str> = stroke_ids.iter().map(String::as_str).collect();
    page.strokes
        .iter()
        .filter(|stroke| is_handwriting(stroke) && wanted.contains(stroke.stroke_id.as_str()))
        .map(|stroke| stroke.bounding_box)
        .reduce(|a, b| a.union(&b))
        .map(|bbox| bbox.inflate(LINE_PADDING))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::ocr_result::OcrResult;
    use crate::search::search_index::SearchQuery;
    use crate::storage::document_data::DocumentData;
    use crate::stroke::stroke::Stroke;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::stroke::stroke_style::StrokeStyle;
    use crate::tool::tool_type::ToolType;

    fn pen(id: &str, x: f32, y: f32) -> Stroke {
        Stroke::new(
            id.into(),
            "page_001".into(),
            ToolType::Pen,
            StrokeStyle::pen("#111111", 1.0),
            vec![StrokePoint::new(x, y, 1), StrokePoint::new(x + 8.0, y + 10.0, 2)],
            1,
        )
    }

    /// Two lines: a, b on top; c below.
    fn engine() -> WritingEngine {
        let mut document = DocumentData::new("d", "d", 720.0, 960.0);
        for stroke in [pen("a", 0.0, 0.0), pen("b", 20.0, 0.0), pen("c", 0.0, 60.0)] {
            document.pages[0].add_stroke(stroke);
        }
        WritingEngine::from_document(document)
    }

    fn next(engine: &mut WritingEngine) -> Option<Vec<String>> {
        engine.next_unindexed_handwriting_line("page_001").map(|line| line.stroke_ids)
    }

    #[test]
    fn lines_are_read_once_each_and_new_ink_reopens_only_its_line() {
        let mut engine = engine();
        let first = engine.next_unindexed_handwriting_line("page_001").unwrap();
        assert_eq!(first.stroke_ids, vec!["a", "b"]);
        assert_eq!(first.strokes.len(), 2);
        assert!(engine.apply_handwriting_line(&first, "회의록"));
        let second = engine.next_unindexed_handwriting_line("page_001").unwrap();
        assert_eq!(second.stroke_ids, vec!["c"]);
        // A doodle reads as nothing: stored as a marker, not read again.
        assert!(engine.apply_handwriting_line(&second, ""));
        assert_eq!(next(&mut engine), None);
        assert_eq!(engine.search_handwriting_with_query(SearchQuery::new("회의록")).len(), 1);

        // A stroke added to the top line reopens that line only; storing it
        // replaces the old entry instead of adding a second one.
        engine.document_mut().pages[0].add_stroke(pen("d", 40.0, 0.0));
        let grown = engine.next_unindexed_handwriting_line("page_001").unwrap();
        assert_eq!(grown.stroke_ids, vec!["a", "b", "d"]);
        assert!(engine.apply_handwriting_line(&grown, "회의록 정리"));
        assert_eq!(next(&mut engine), None);
        let texts: Vec<&str> = engine.search_index().entries.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, vec!["", "회의록 정리"]);
        assert!(engine.document().search_blocks.iter().any(|block| block.text == "회의록 정리"));
    }

    #[test]
    fn an_erase_reopens_the_rest_of_the_line_and_a_late_result_is_refused() {
        let mut engine = engine();
        let top = engine.next_unindexed_handwriting_line("page_001").unwrap();
        // The line loses a stroke while it is being read: the result is refused.
        engine.document_mut().pages[0].remove_stroke("b");
        assert!(!engine.apply_handwriting_line(&top, "stale"));
        assert_eq!(next(&mut engine), Some(vec!["a".to_string()]));

        let line = engine.next_unindexed_handwriting_line("page_001").unwrap();
        assert!(engine.apply_handwriting_line(&line, "kept"));
        engine.document_mut().pages[0].remove_stroke("a");
        // The stale entry is dropped and nothing of the line is left to read.
        assert_eq!(next(&mut engine), Some(vec!["c".to_string()]));
        assert!(engine.search_index().entries.iter().all(|e| e.text != "kept"));
    }

    /// A line the user corrected in the OCR panel (grouped by the editor, maybe
    /// differently) covers its strokes, so the indexer leaves it alone; a moved
    /// stroke only re-fits the entry's box.
    #[test]
    fn panel_corrections_are_kept_and_follow_moved_ink() {
        let mut engine = engine();
        engine.apply_ocr_result(OcrResult {
            page_id: "page_001".into(),
            block_id: "local_ai_line_0".into(),
            text: "corrected".into(),
            confidence: 1.0,
            bbox: Rect::new(0.0, 0.0, 1.0, 1.0),
            stroke_ids: vec!["a".into(), "b".into(), "c".into()],
        });
        assert_eq!(next(&mut engine), None);
        let entry = &engine.search_index().entries[0];
        assert_eq!((entry.text.as_str(), entry.confidence), ("corrected", 1.0));
        assert!(entry.bbox.height > 60.0, "box re-fitted to the strokes it names");
    }

    /// Review §10.2 #5: a rebuild drops only the indexer's own lines; the lines
    /// come back as unindexed, a panel correction stays.
    #[test]
    fn clearing_drops_indexer_lines_but_keeps_corrections() {
        let mut engine = engine();
        let top = engine.next_unindexed_handwriting_line("page_001").unwrap();
        assert!(engine.apply_handwriting_line(&top, "english guess"));
        engine.apply_ocr_result(OcrResult {
            page_id: "page_001".into(),
            block_id: "local_ai_line_1".into(),
            text: "corrected".into(),
            confidence: 1.0,
            bbox: Rect::new(0.0, 60.0, 10.0, 10.0),
            stroke_ids: vec!["c".into()],
        });
        assert_eq!(engine.clear_handwriting_lines(), 1);
        assert_eq!(next(&mut engine), Some(vec!["a".to_string(), "b".to_string()]));
        assert!(engine.document().search_blocks.iter().all(|block| block.text != "english guess"));
        assert!(engine.search_index().entries.iter().any(|entry| entry.text == "corrected"));
    }

    #[test]
    fn lasso_lines_use_only_the_selected_strokes() {
        let engine = engine();
        let lines = engine.handwriting_lines_of("page_001", &["b".into(), "c".into(), "nope".into()]);
        let ids: Vec<Vec<String>> = lines.into_iter().map(|line| line.stroke_ids).collect();
        assert_eq!(ids, vec![vec!["b".to_string()], vec!["c".to_string()]]);
    }
}
