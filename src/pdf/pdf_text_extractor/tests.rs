#[cfg(test)]
mod tests {
    use super::*;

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
}
