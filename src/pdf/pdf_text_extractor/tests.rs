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

/// How Korean PDFs from word processors usually carry text: a Type0 font with
/// Identity-H, glyph ids in the content stream, and a ToUnicode CMap that maps
/// them back to Hangul. The extractor has no CMap support yet, so this fails
/// (it reads the glyph ids as text). Kept as the acceptance test for that work.
#[test]
#[ignore = "ToUnicode/CMap decoding not implemented: Korean PDF text comes out as glyph ids"]
fn extracts_korean_through_a_to_unicode_cmap() {
    let pdf = br#"%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Count 1 /Kids [3 0 R] >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >> endobj
4 0 obj << /Length 40 >> stream
BT /F1 12 Tf 72 720 Td <0A3C0B12> Tj ET
endstream endobj
5 0 obj << /Type /Font /Subtype /Type0 /BaseFont /NanumGothic /Encoding /Identity-H /ToUnicode 6 0 R >> endobj
6 0 obj << /Length 200 >> stream
/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
1 begincodespacerange
<0000> <FFFF>
endcodespacerange
2 beginbfchar
<0A3C> <D55C>
<0B12> <AE00>
endbfchar
endcmap
end
end
endstream endobj
"#;

    assert_eq!(extract_pdf_page_text(pdf, 1).as_deref(), Some("한글"));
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
