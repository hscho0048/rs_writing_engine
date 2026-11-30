use serde::{Deserialize, Serialize};

use crate::geometry::Rect;

use super::handwriting_index::HandwritingIndexEntry;
use super::ocr_result::OcrResult;

/// Every field but `text` is optional on the wire: the home screen sends
/// `{ text, limit }` and, without these defaults, serde rejected it for the
/// missing `case_sensitive` — so library search silently returned nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    pub text: String,
    pub page_id: Option<String>,
    pub case_sensitive: bool,
    pub limit: Option<usize>,
    pub min_confidence: Option<f32>,
}

impl SearchQuery {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextMatchRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchResult {
    pub page_id: String,
    pub block_id: String,
    pub text: String,
    pub snippet: String,
    pub bbox: Rect,
    pub stroke_ids: Vec<String>,
    pub confidence: f32,
    pub score: f32,
    pub match_ranges: Vec<TextMatchRange>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchIndex {
    pub entries: Vec<HandwritingIndexEntry>,
}

impl SearchIndex {
    /// Writes one block. Empty text with no strokes is a tombstone: the block is
    /// removed. A block with strokes goes through [`Self::put_stroke_entry`], so
    /// it replaces whatever else on the page names those strokes, and empty text
    /// is kept as a "read, nothing there" marker.
    pub fn apply_ocr_result(&mut self, result: OcrResult) {
        self.entries.retain(|entry| {
            !(entry.page_id == result.page_id && entry.block_id == result.block_id)
        });
        let entry = HandwritingIndexEntry {
            page_id: result.page_id,
            block_id: result.block_id,
            text: result.text,
            confidence: result.confidence,
            bbox: result.bbox,
            stroke_ids: result.stroke_ids,
            folded: FoldedText::default(),
        };
        if !entry.stroke_ids.is_empty() {
            self.put_stroke_entry(entry);
        } else if !entry.text.trim().is_empty() {
            entry.folded.get(&entry.text, ignores_whitespace(&entry));
            self.entries.push(entry);
        }
    }

    /// Stores an entry backed by strokes, first removing the page's entries that
    /// share any of them (and any with the same block id): one stroke is read
    /// by exactly one line, whether the line came from the background indexer
    /// or from a correction in the OCR panel.
    pub fn put_stroke_entry(&mut self, entry: HandwritingIndexEntry) {
        let ids: std::collections::HashSet<&str> = entry.stroke_ids.iter().map(String::as_str).collect();
        self.entries.retain(|other| {
            other.page_id != entry.page_id
                || (other.block_id != entry.block_id
                    && !other.stroke_ids.iter().any(|id| ids.contains(id.as_str())))
        });
        entry.folded.get(&entry.text, ignores_whitespace(&entry));
        self.entries.push(entry);
    }

    pub fn apply_ocr_results(&mut self, results: impl IntoIterator<Item = OcrResult>) {
        for result in results {
            self.apply_ocr_result(result);
        }
    }

    pub fn search(&self, query: &SearchQuery) -> Vec<SearchResult> {
        search_entries(self.entries.iter(), query)
    }
}

/// [`SearchIndex::search`] over any set of entries — the engine passes only the
/// entries still backed by ink, plus typed text boxes read straight off the page.
///
/// Whitespace is ignored on both sides: handwriting recognizers space words
/// unpredictably, so "회의 록" must find "회의록" and the other way round.
pub fn search_entries<'a>(
    entries: impl Iterator<Item = &'a HandwritingIndexEntry>,
    query: &SearchQuery,
) -> Vec<SearchResult> {
    let query_text = query.text.trim();
    // Handwriting entries match with whitespace ignored, the rest as written.
    let (spaceless_needle, _) = fold(query_text, !query.case_sensitive, true);
    let (exact_needle, _) = fold(query_text, !query.case_sensitive, false);
    if spaceless_needle.is_empty() {
        return Vec::new();
    }

    let mut results: Vec<SearchResult> = entries
        .filter(|entry| {
            query
                .page_id
                .as_ref()
                .is_none_or(|page_id| &entry.page_id == page_id)
        })
        .filter(|entry| {
            query
                .min_confidence
                .is_none_or(|min_confidence| entry.confidence >= min_confidence)
        })
        .filter_map(|entry| {
            let spaceless = ignores_whitespace(entry);
            let case_sensitive;
            let (comparison_text, char_map) = if query.case_sensitive {
                case_sensitive = fold(&entry.text, false, spaceless);
                (&case_sensitive.0, &case_sensitive.1)
            } else {
                let folded = entry.folded.get(&entry.text, spaceless);
                (&folded.0, &folded.1)
            };
            let needle = if spaceless { &spaceless_needle } else { &exact_needle };
            let ranges = find_match_ranges(comparison_text, needle, char_map);
            if ranges.is_empty() {
                return None;
            }

            Some(SearchResult {
                page_id: entry.page_id.clone(),
                block_id: entry.block_id.clone(),
                text: entry.text.clone(),
                snippet: snippet_around_first_match(&entry.text, &ranges[0]),
                bbox: entry.bbox,
                stroke_ids: entry.stroke_ids.clone(),
                confidence: entry.confidence,
                score: score_entry(entry, ranges.len()),
                match_ranges: ranges,
            })
        })
        .collect();

    results.sort_by(|left, right| {
        right
            .score
            .partial_cmp(&left.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.page_id.cmp(&right.page_id))
    });

    if let Some(limit) = query.limit {
        results.truncate(limit);
    }

    results
}

/// `text` without whitespace and, when `fold_case`, lowercased one char to one
/// char, plus for every kept char its char index in `text`. Match ranges are
/// reported as char indices into the original text, so the map carries them
/// back; a length-changing `str::to_lowercase` (e.g. 'İ' -> 2 chars) would
/// break it, hence `to_lowercase().next()`.
fn fold(text: &str, fold_case: bool, strip_whitespace: bool) -> (String, Vec<usize>) {
    let mut folded = (String::new(), Vec::new());
    let mut after_space = false;
    for (index, ch) in text.chars().enumerate() {
        // Whitespace: dropped for handwriting; otherwise any run of it (a PDF's
        // line breaks between words included) counts as one space.
        if ch.is_whitespace() {
            if !strip_whitespace && !after_space {
                folded.0.push(' ');
                folded.1.push(index);
            }
            after_space = true;
            continue;
        }
        after_space = false;
        folded.0.push(if fold_case { ch.to_lowercase().next().unwrap_or(ch) } else { ch });
        folded.1.push(index);
    }
    folded
}

/// Block id prefix of the search entries read off typed text boxes (built per
/// search from `Stroke.text`, never stored).
pub const TEXT_BOX_BLOCK_PREFIX: &str = "text_box:";

/// Whether whitespace is ignored when matching `entry`: only for handwriting,
/// whose recognizers space words unpredictably. PDF text and typed text are
/// matched as written, or "가방" would find "아버지가 방에" (review §10.3 #7).
pub fn ignores_whitespace(entry: &HandwritingIndexEntry) -> bool {
    !entry.stroke_ids.is_empty() && !entry.block_id.starts_with(TEXT_BOX_BLOCK_PREFIX)
}

/// `fold(text, true, ignores_whitespace(entry))` computed once per index entry —
/// when it is indexed, or on the first search for entries loaded from disk —
/// instead of once per entry per query. An entry's kind never changes, so one
/// cached variant is enough. Derived data: never serialized, ignored by
/// equality, copied by clone.
#[derive(Clone, Debug, Default)]
pub struct FoldedText(std::sync::OnceLock<(String, Vec<usize>)>);

impl FoldedText {
    pub fn get(&self, text: &str, strip_whitespace: bool) -> &(String, Vec<usize>) {
        self.0.get_or_init(|| fold(text, true, strip_whitespace))
    }
}

impl PartialEq for FoldedText {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// Matches of `needle` in the folded `text`, as char ranges into the ORIGINAL
/// text (`char_map` from [`fold`]); a range spans any whitespace inside the match.
fn find_match_ranges(text: &str, needle: &str, char_map: &[usize]) -> Vec<TextMatchRange> {
    if needle.is_empty() {
        return Vec::new();
    }

    let mut ranges = Vec::new();
    let mut search_start = 0;
    while let Some(byte_index) = text[search_start..].find(needle) {
        let start_byte = search_start + byte_index;
        let end_byte = start_byte + needle.len();
        let start = byte_to_char_index(text, start_byte);
        let end = byte_to_char_index(text, end_byte);
        ranges.push(TextMatchRange {
            start: char_map[start],
            end: char_map[end - 1] + 1,
        });
        search_start = end_byte;
    }
    ranges
}

fn byte_to_char_index(text: &str, byte_index: usize) -> usize {
    text[..byte_index].chars().count()
}

fn snippet_around_first_match(text: &str, range: &TextMatchRange) -> String {
    let chars: Vec<char> = text.chars().collect();
    let start = range.start.saturating_sub(18);
    let end = (range.end + 18).min(chars.len());
    let mut snippet: String = chars[start..end].iter().collect();
    if start > 0 {
        snippet.insert_str(0, "...");
    }
    if end < chars.len() {
        snippet.push_str("...");
    }
    snippet
}

fn score_entry(entry: &HandwritingIndexEntry, match_count: usize) -> f32 {
    let confidence = entry.confidence.clamp(0.0, 1.0);
    let match_bonus = (match_count as f32 * 0.08).min(0.3);
    (confidence * 0.7) + 0.3 + match_bonus
}

#[cfg(test)]
mod whitespace_tests {
    use super::{SearchIndex, SearchQuery, TextMatchRange};
    use crate::geometry::Rect;
    use crate::search::ocr_result::OcrResult;

    fn index_of(text: &str) -> SearchIndex {
        indexed(text, vec!["s1".into()])
    }

    fn indexed(text: &str, stroke_ids: Vec<String>) -> SearchIndex {
        let mut index = SearchIndex::default();
        index.apply_ocr_result(OcrResult {
            page_id: "p".into(),
            block_id: "b".into(),
            text: text.into(),
            confidence: 1.0,
            bbox: Rect::new(0.0, 0.0, 1.0, 1.0),
            stroke_ids,
        });
        index
    }

    /// Spacing differs between what was recognized and what is typed, both ways;
    /// the range still points at the original text, spaces included.
    #[test]
    fn matching_ignores_whitespace_on_both_sides() {
        let spaced = index_of("오늘 회의 록 정리");
        let hits = spaced.search(&SearchQuery::new("회의록"));
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].match_ranges,
            vec![TextMatchRange { start: 3, end: 7 }]
        );

        let joined = index_of("Meeting Notes: 회의록");
        assert_eq!(joined.search(&SearchQuery::new("회의 록")).len(), 1);
        assert_eq!(
            joined.search(&SearchQuery::new("meetingnotes"))[0].match_ranges[0],
            TextMatchRange { start: 0, end: 13 }
        );
        assert!(joined.search(&SearchQuery::new("   ")).is_empty());

        // PDF text (no strokes) and typed text boxes match as written.
        let printed = indexed("아버지가 방에 들어가신다 car tire", Vec::new());
        assert!(printed.search(&SearchQuery::new("가방")).is_empty());
        assert!(printed.search(&SearchQuery::new("art")).is_empty());
        assert_eq!(printed.search(&SearchQuery::new("가 방")).len(), 1);
        // A PDF breaks lines between words: a run of whitespace is one space.
        let broken = indexed("데이터
분석   기획", Vec::new());
        assert_eq!(broken.search(&SearchQuery::new("데이터 분석 기획")).len(), 1);
        assert!(broken.search(&SearchQuery::new("데이터분석")).is_empty());
        let mut typed = SearchIndex::default();
        typed.apply_ocr_result(OcrResult {
            page_id: "p".into(),
            block_id: format!("{}t1", super::TEXT_BOX_BLOCK_PREFIX),
            text: "car tire".into(),
            confidence: 1.0,
            bbox: Rect::new(0.0, 0.0, 1.0, 1.0),
            stroke_ids: vec!["t1".into()],
        });
        assert!(typed.search(&SearchQuery::new("art")).is_empty());
    }
}

#[cfg(test)]
mod query_wire_tests {
    use super::SearchQuery;

    /// The home screen's query carries only `text` and `limit`.
    #[test]
    fn a_text_and_limit_only_query_deserializes() {
        let query: SearchQuery =
            serde_json::from_str(r#"{"text":"메모","limit":60}"#).expect("partial query");
        assert_eq!(query.text, "메모");
        assert_eq!(query.limit, Some(60));
        assert!(!query.case_sensitive);
        assert_eq!((query.page_id, query.min_confidence), (None, None));
    }
}
