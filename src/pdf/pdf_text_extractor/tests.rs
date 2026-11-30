use super::extract_pdf_page_text;

#[test]
fn extracts_text_from_uncompressed_page_stream() {
    let pdf = br#"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Count 1 /Kids [3 0 R] >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R >> endobj
4 0 obj << /Length 72 >> stream
BT /F1 12 Tf 72 720 Td (Hello PDF) Tj T* [(Second) 120 ( line)] TJ ET
endstream endobj
"#;

    assert_eq!(
        extract_pdf_page_text(pdf, 1).as_deref(),
        Some("Hello PDF\nSecond line")
    );
}

#[test]
fn extracts_text_from_flate_page_stream() {
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    let content = b"BT /F1 12 Tf 72 720 Td <0046006c006100740065> Tj ET";
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(content).unwrap();
    let compressed = encoder.finish().unwrap();

    let mut pdf = b"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Count 1 /Kids [3 0 R] >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R >> endobj
4 0 obj << /Filter /FlateDecode /Length "
        .to_vec();
    pdf.extend_from_slice(compressed.len().to_string().as_bytes());
    pdf.extend_from_slice(b" >> stream\n");
    pdf.extend_from_slice(&compressed);
    pdf.extend_from_slice(b"\nendstream endobj\n");

    assert_eq!(extract_pdf_page_text(&pdf, 1).as_deref(), Some("Flate"));
}

#[test]
fn extracts_every_page_in_one_pass_in_page_number_order() {
    let pdf = br#"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Count 3 /Kids [3 0 R 5 0 R 7 0 R] >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R >> endobj
4 0 obj << /Length 24 >> stream
BT (First page) Tj ET
endstream endobj
5 0 obj << /Type /Page /Parent 2 0 R >> endobj
7 0 obj << /Type /Page /Parent 2 0 R /Contents 8 0 R >> endobj
8 0 obj << /Length 24 >> stream
BT (Third page) Tj ET
endstream endobj
"#;

    let pages = super::extract_pdf_pages_text(pdf);
    assert_eq!(pages, vec!["First page", "", "Third page"]);
    for (index, text) in pages.iter().enumerate() {
        assert_eq!(extract_pdf_page_text(pdf, index + 1).unwrap_or_default(), *text);
    }
    assert!(super::extract_pdf_pages_text(b"not a pdf").is_empty());
}

/// A one-page PDF with font F1 = `font`, written by lopdf (xref and all, like a
/// real file) so the font-aware reader can open it.
#[cfg(not(target_arch = "wasm32"))]
fn pdf_with_font(content: &str, font: impl FnOnce(&mut lopdf::Document) -> lopdf::Dictionary) -> Vec<u8> {
    use lopdf::{dictionary, Document, Object, Stream};
    let mut doc = Document::with_version("1.5");
    let font = font(&mut doc);
    let font_id = doc.add_object(font);
    let content_id = doc.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
    let pages_id = doc.new_object_id();
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "Contents" => content_id,
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
    });
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
    }));
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    bytes
}

/// How Korean PDFs from word processors carry text: a Type0 font with
/// Identity-H, glyph ids in the content stream, and a ToUnicode CMap mapping
/// them back to Hangul through bfchar and bfrange entries (plan §9, ②).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn extracts_korean_through_a_to_unicode_cmap() {
    use lopdf::{dictionary, Stream};
    // The standard ToUnicode template word processors write.
    let cmap = "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
        /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
        /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
        1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n\
        1 beginbfchar\n<0A3C> <D55C>\nendbfchar\n\
        1 beginbfrange\n<0B12> <0B13> <AE00>\nendbfrange\n\
        endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    let pdf = pdf_with_font("BT /F1 12 Tf 72 720 Td <0A3C0B12> Tj T* [<0A3C> -400 <0B13>] TJ ET", |doc| {
        let to_unicode = doc.add_object(Stream::new(dictionary! {}, cmap.as_bytes().to_vec()));
        dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "NanumGothic",
            "Encoding" => "Identity-H", "ToUnicode" => to_unicode,
        }
    });

    assert_eq!(extract_pdf_page_text(&pdf, 1).as_deref(), Some("한글\n한 긁"));
}

/// A CID font without a ToUnicode map has only glyph ids: no text, not junk.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_cid_font_without_to_unicode_reads_as_no_text() {
    use lopdf::dictionary;
    let pdf = pdf_with_font("BT /F1 12 Tf 72 720 Td <0A3C0B12> Tj ET", |_| {
        dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "NanumGothic", "Encoding" => "Identity-H",
        }
    });
    assert_eq!(extract_pdf_page_text(&pdf, 1), None);
    assert_eq!(super::extract_pdf_pages_text(&pdf), vec![String::new()]);
}

/// Glyph ids read as text (no ToUnicode) are junk, not a page's text.
#[test]
fn undecodable_text_counts_as_none() {
    use super::looks_garbled;
    assert!(looks_garbled("< \u{12}"));
    assert!(looks_garbled("\u{1}\u{2}\u{3}abc"));
    assert!(!looks_garbled("Hello PDF\nSecond line"));
    assert!(!looks_garbled("한글 본문입니다"));
    assert!(!looks_garbled(""));
}

/// Manual check on real PDFs, read only:
/// `INKDESK_PDF_DIR=<dir> cargo test reads_real_pdfs -- --ignored --nocapture`
#[test]
#[ignore = "needs a directory of real PDFs"]
fn reads_real_pdfs() {
    let dir = std::env::var("INKDESK_PDF_DIR").expect("INKDESK_PDF_DIR");
    let mut paths: Vec<_> = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for path in paths.iter().filter(|p| p.extension().is_some_and(|e| e == "pdf")) {
        let bytes = std::fs::read(path).unwrap();
        if bytes.len() > 64 * 1024 * 1024 {
            continue;
        }
        let started = std::time::Instant::now();
        let pages = super::extract_pdf_pages_text(&bytes);
        let with_text = pages.iter().filter(|t| !t.is_empty()).count();
        let hangul = pages.iter().filter(|t| t.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))).count();
        let sample: String = pages.iter().find(|t| !t.is_empty()).map(|t| t.replace('\n', " / ").chars().take(90).collect()).unwrap_or_default();
        println!(
            "{} | {} KB | {} pages, {} with text, {} with Hangul | {:?} | {sample}",
            path.file_name().unwrap().to_string_lossy(), bytes.len() / 1024, pages.len(), with_text, hangul, started.elapsed()
        );
    }
}

/// Plan §11.3-3: a line placed glyph by glyph reads as words again; ordinary
/// lines, one-letter words included, keep their spaces.
#[test]
fn glyph_by_glyph_lines_are_joined_into_words() {
    use super::extraction::join_spaced_glyphs;
    assert_eq!(join_spaced_glyphs("A MK 면 접 이 론 개 념 서 · 문 제 집"), "A MK 면접이론개념서·문제집");
    assert_eq!(join_spaced_glyphs("조 호 성 A MK"), "조호성A MK");
    assert_eq!(join_spaced_glyphs("I solved it by a new way"), "I solved it by a new way");
    assert_eq!(join_spaced_glyphs("데이터 분석 준전문가"), "데이터 분석 준전문가");
    assert_eq!(join_spaced_glyphs("a b"), "a b");
}

/// Manual check, read only: which Korean words a real PDF's text finds.
/// `INKDESK_PDF=<file> INKDESK_WORDS=면접,이론 cargo test --release --lib finds_words_in_a_real_pdf -- --ignored --nocapture`
#[test]
#[ignore = "needs a real PDF"]
fn finds_words_in_a_real_pdf() {
    use crate::search::handwriting_index::HandwritingIndexEntry;
    use crate::search::search_index::{search_entries, SearchQuery};
    let path = std::env::var("INKDESK_PDF").expect("INKDESK_PDF");
    let words = std::env::var("INKDESK_WORDS").expect("INKDESK_WORDS");
    let pages = super::extract_pdf_pages_text(&std::fs::read(&path).unwrap());
    let singles = |text: &str| {
        let tokens: Vec<&str> = text.split_whitespace().collect();
        let hangul = tokens.iter().filter(|t| t.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c)));
        let total = hangul.clone().count().max(1);
        hangul.filter(|t| t.chars().count() == 1).count() * 100 / total
    };
    let all: String = pages.join("\n");
    println!("{path}: {} pages, one-letter Hangul tokens {}%", pages.len(), singles(&all));
    // The engine's own pdf_text entry: no strokes, so matched as written.
    let entries: Vec<HandwritingIndexEntry> = pages
        .iter()
        .enumerate()
        .map(|(i, text)| HandwritingIndexEntry {
            page_id: format!("page_{:03}", i + 1),
            block_id: "pdf_text".into(),
            text: text.clone(),
            confidence: 1.0,
            bbox: crate::geometry::Rect::new(0.0, 0.0, 1.0, 1.0),
            stroke_ids: Vec::new(),
            folded: Default::default(),
        })
        .collect();
    for word in words.split(',') {
        let hits = search_entries(entries.iter(), &SearchQuery::new(word));
        println!("  {word}: {} pages", hits.len());
    }
}
