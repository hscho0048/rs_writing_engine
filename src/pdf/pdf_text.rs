//! Checks on a page's PDF text. The text itself is read by the frontend with
//! pdf.js (screens/pdf-text.js) and stored through
//! `DocumentData::store_pdf_text`; the engine no longer parses PDFs for text
//! (plan §11.11: the byte scanner and the lopdf reader it replaced lost word
//! gaps, and reading the whole file cost twice its size in memory).

/// Whether page text is mostly junk: glyph ids read as characters come out as
/// control characters, replacement or private-use characters, or (a subset
/// font decoded without its map) punctuation like `!"" #$%$`. Indexing or
/// summarizing that is worse than no text (plan §10.2 #3).
pub fn looks_garbled(text: &str) -> bool {
    let (mut total, mut junk, mut words) = (0usize, 0usize, 0usize);
    for ch in text.chars().filter(|ch| !ch.is_whitespace()) {
        total += 1;
        if ch.is_control() || ch == '\u{FFFD}' || ('\u{E000}'..='\u{F8FF}').contains(&ch) {
            junk += 1;
        }
        if ch.is_alphanumeric() {
            words += 1;
        }
    }
    // ponytail: share thresholds. A real page has next to no junk, and even a
    // page of code or formulas is mostly letters and digits.
    total > 0 && (junk * 10 > total || words * 10 < total * 3)
}

#[cfg(test)]
mod tests {
    use super::looks_garbled;

    #[test]
    fn undecodable_text_counts_as_none() {
        assert!(looks_garbled("< \u{12}"));
        assert!(looks_garbled("\u{1}\u{2}\u{3}abc"));
        assert!(looks_garbled("!\"\" #$%$ &'()*"));
        assert!(!looks_garbled("Hello PDF\nSecond line"));
        assert!(!looks_garbled("한글 본문입니다"));
        assert!(!looks_garbled(""));
    }
}
