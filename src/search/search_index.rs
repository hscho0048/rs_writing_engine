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
            page_id: None,
            case_sensitive: false,
            limit: None,
            min_confidence: None,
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
    pub fn apply_ocr_result(&mut self, result: OcrResult) {
        if result.text.trim().is_empty() {
            self.entries.retain(|entry| {
                !(entry.page_id == result.page_id && entry.block_id == result.block_id)
            });
            return;
        }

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
        entry.folded.get(&entry.text);
        self.entries.push(entry);
    }

    pub fn apply_ocr_results(&mut self, results: impl IntoIterator<Item = OcrResult>) {
        for result in results {
            self.apply_ocr_result(result);
        }
    }

    pub fn search(&self, query: &SearchQuery) -> Vec<SearchResult> {
        let needle = query.text.trim();
        if needle.is_empty() {
            return Vec::new();
        }

        let comparison_needle = if query.case_sensitive {
            needle.to_string()
        } else {
            fold_case(needle)
        };

        let mut results: Vec<SearchResult> = self
            .entries
            .iter()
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
                let comparison_text: &str = if query.case_sensitive {
                    &entry.text
                } else {
                    entry.folded.get(&entry.text)
                };
                let ranges = find_match_ranges(comparison_text, &comparison_needle);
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

    pub fn search_text(&self, text: &str) -> Vec<SearchResult> {
        self.search(&SearchQuery::new(text))
    }
}

/// Lowercases each char to a single representative char so the result has the
/// SAME char count as the input. Match ranges are reported as char indices into
/// the original text, so a length-changing `str::to_lowercase` (e.g. 'İ' -> 2
/// chars) would misalign every highlight/snippet. This keeps a 1:1 mapping.
fn fold_case(text: &str) -> String {
    text.chars()
        .map(|ch| ch.to_lowercase().next().unwrap_or(ch))
        .collect()
}

/// `fold_case(text)` computed once per index entry — when it is indexed, or on
/// the first search for entries loaded from disk — instead of once per entry per
/// query. Derived data: never serialized, ignored by equality, copied by clone.
#[derive(Clone, Debug, Default)]
pub struct FoldedText(std::sync::OnceLock<String>);

impl FoldedText {
    pub fn get(&self, text: &str) -> &str {
        self.0.get_or_init(|| fold_case(text))
    }
}

impl PartialEq for FoldedText {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

fn find_match_ranges(text: &str, needle: &str) -> Vec<TextMatchRange> {
    if needle.is_empty() {
        return Vec::new();
    }

    let mut ranges = Vec::new();
    let mut search_start = 0;
    while let Some(byte_index) = text[search_start..].find(needle) {
        let start_byte = search_start + byte_index;
        let end_byte = start_byte + needle.len();
        ranges.push(TextMatchRange {
            start: byte_to_char_index(text, start_byte),
            end: byte_to_char_index(text, end_byte),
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
mod query_wire_tests {
    use super::SearchQuery;

    /// The home screen's query carries only `text` and `limit`.
    #[test]
    fn a_text_and_limit_only_query_deserializes() {
        let query: SearchQuery = serde_json::from_str(r#"{"text":"메모","limit":60}"#).expect("partial query");
        assert_eq!(query.text, "메모");
        assert_eq!(query.limit, Some(60));
        assert!(!query.case_sensitive);
        assert_eq!((query.page_id, query.min_confidence), (None, None));
    }
}
