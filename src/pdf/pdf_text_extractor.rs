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

pub fn extract_pdf_text_pages(pdf_bytes: &[u8]) -> Vec<PdfPageText> {
    if !pdf_bytes.starts_with(b"%PDF-") {
        return Vec::new();
    }

    let objects = parse_indirect_objects(pdf_bytes);
    if objects.is_empty() {
        return Vec::new();
    }

    let object_map: HashMap<(u32, u16), &RawPdfObject> = objects
        .iter()
        .map(|object| ((object.number, object.generation), object))
        .collect();
    let mut pages: Vec<&RawPdfObject> = objects
        .iter()
        .filter(|object| is_page_object(&object.body))
        .collect();
    pages.sort_by_key(|object| object.start);

    pages
        .into_iter()
        .enumerate()
        .filter_map(|(index, page)| {
            let text = extract_page_text(page, &object_map);
            (!text.is_empty()).then_some(PdfPageText {
                page_number: index + 1,
                text,
            })
        })
        .collect()
}

pub fn extract_pdf_page_text(pdf_bytes: &[u8], page_number: usize) -> Option<String> {
    if page_number == 0 || !pdf_bytes.starts_with(b"%PDF-") {
        return None;
    }

    let objects = parse_indirect_objects(pdf_bytes);
    if objects.is_empty() {
        return None;
    }

    let object_map: HashMap<(u32, u16), &RawPdfObject> = objects
        .iter()
        .map(|object| ((object.number, object.generation), object))
        .collect();
    let mut pages: Vec<&RawPdfObject> = objects
        .iter()
        .filter(|object| is_page_object(&object.body))
        .collect();
    pages.sort_by_key(|object| object.start);

    let page = *pages.get(page_number - 1)?;
    let text = extract_page_text(page, &object_map);
    (!text.is_empty()).then_some(text)
}

fn extract_page_text(
    page: &RawPdfObject,
    object_map: &HashMap<(u32, u16), &RawPdfObject>,
) -> String {
    let mut text = String::new();
    let content_refs = page_content_refs(&page.body);
    if content_refs.is_empty() {
        if let Some(stream) = decoded_stream_for_object(page) {
            append_content_text(&mut text, &extract_text_from_content(&stream));
        }
    } else {
        for reference in content_refs {
            if let Some(object) = object_map.get(&reference) {
                if let Some(stream) = decoded_stream_for_object(object) {
                    append_content_text(&mut text, &extract_text_from_content(&stream));
                }
            }
        }
    }
    normalize_extracted_text(&text)
}

fn parse_indirect_objects(pdf_bytes: &[u8]) -> Vec<RawPdfObject> {
    let mut objects = Vec::new();
    let mut cursor = 0;
    while let Some(marker_index) = find_bytes(pdf_bytes, b" obj", cursor) {
        let header_start = pdf_bytes[..marker_index]
            .iter()
            .rposition(|byte| *byte == b'\n' || *byte == b'\r')
            .map(|index| index + 1)
            .unwrap_or(0);
        let header = String::from_utf8_lossy(&pdf_bytes[header_start..marker_index]);
        let mut parts = header.split_ascii_whitespace().rev();
        let Some(generation) = parts.next().and_then(|part| part.parse::<u16>().ok()) else {
            cursor = marker_index + 4;
            continue;
        };
        let Some(number) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
            cursor = marker_index + 4;
            continue;
        };
        let body_start = marker_index + b" obj".len();
        let Some(end_index) = find_bytes(pdf_bytes, b"endobj", body_start) else {
            break;
        };
        objects.push(RawPdfObject {
            number,
            generation,
            start: header_start,
            body: pdf_bytes[body_start..end_index].to_vec(),
        });
        cursor = end_index + b"endobj".len();
    }
    objects
}

fn is_page_object(body: &[u8]) -> bool {
    let text = String::from_utf8_lossy(body);
    (text.contains("/Type /Page") || text.contains("/Type/Page"))
        && !text.contains("/Type /Pages")
        && !text.contains("/Type/Pages")
}

fn page_content_refs(body: &[u8]) -> Vec<(u32, u16)> {
    let text = String::from_utf8_lossy(body);
    let Some(contents_index) = text.find("/Contents") else {
        return Vec::new();
    };
    let after = text[contents_index + "/Contents".len()..].trim_start();
    if let Some(after_array) = after.strip_prefix('[') {
        let end = after_array.find(']').unwrap_or(after_array.len());
        return indirect_refs_from_text(&after_array[..end]);
    }

    let mut parts = after.split_ascii_whitespace();
    let Some(number) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
        return Vec::new();
    };
    let Some(generation) = parts.next().and_then(|part| part.parse::<u16>().ok()) else {
        return Vec::new();
    };
    if parts.next() == Some("R") {
        vec![(number, generation)]
    } else {
        Vec::new()
    }
}

fn indirect_refs_from_text(text: &str) -> Vec<(u32, u16)> {
    let parts: Vec<&str> = text.split_ascii_whitespace().collect();
    let mut refs = Vec::new();
    for window in parts.windows(3) {
        if window[2] != "R" {
            continue;
        }
        if let (Ok(number), Ok(generation)) = (window[0].parse::<u32>(), window[1].parse::<u16>()) {
            refs.push((number, generation));
        }
    }
    refs
}

fn decoded_stream_for_object(object: &RawPdfObject) -> Option<Vec<u8>> {
    let stream_index = find_bytes(&object.body, b"stream", 0)?;
    let mut data_start = stream_index + b"stream".len();
    if object.body.get(data_start) == Some(&b'\r') {
        data_start += 1;
    }
    if object.body.get(data_start) == Some(&b'\n') {
        data_start += 1;
    }
    let data_end = find_bytes(&object.body, b"endstream", data_start)?;
    let stream = &object.body[data_start..data_end];
    let dictionary = &object.body[..stream_index];
    if String::from_utf8_lossy(dictionary).contains("FlateDecode") {
        let mut decoder = ZlibDecoder::new(stream);
        let mut decoded = Vec::new();
        if decoder.read_to_end(&mut decoded).is_ok() {
            return Some(decoded);
        }
    }
    Some(stream.to_vec())
}

fn extract_text_from_content(content: &[u8]) -> String {
    let mut cursor = 0;
    let mut in_text = false;
    let mut operands: Vec<String> = Vec::new();
    let mut output = String::new();

    while let Some(token) = next_content_token(content, &mut cursor) {
        match token {
            ContentToken::Literal(bytes) | ContentToken::Hex(bytes) => {
                operands.push(decode_pdf_bytes(&bytes));
            }
            ContentToken::ArrayText(text) => operands.push(text),
            ContentToken::Word(word) => match word.as_str() {
                "BT" => {
                    in_text = true;
                    operands.clear();
                }
                "ET" => {
                    in_text = false;
                    operands.clear();
                    push_newline(&mut output);
                }
                "Tj" | "TJ" => {
                    if in_text {
                        if let Some(text) = operands.pop() {
                            output.push_str(&text);
                        }
                    }
                    operands.clear();
                }
                "'" => {
                    if in_text {
                        push_newline(&mut output);
                        if let Some(text) = operands.pop() {
                            output.push_str(&text);
                        }
                    }
                    operands.clear();
                }
                "\"" => {
                    if in_text {
                        push_newline(&mut output);
                        if let Some(text) = operands.pop() {
                            output.push_str(&text);
                        }
                    }
                    operands.clear();
                }
                "T*" | "Td" | "TD" => {
                    if in_text {
                        push_newline(&mut output);
                    }
                    operands.clear();
                }
                _ if is_pdf_operator(&word) => operands.clear(),
                _ => {}
            },
        }
    }

    output
}

fn next_content_token(content: &[u8], cursor: &mut usize) -> Option<ContentToken> {
    skip_space_and_comments(content, cursor);
    let byte = *content.get(*cursor)?;
    match byte {
        b'(' => Some(ContentToken::Literal(read_literal_string(content, cursor))),
        b'<' if content.get(*cursor + 1) != Some(&b'<') => {
            Some(ContentToken::Hex(read_hex_string(content, cursor)))
        }
        b'[' => Some(ContentToken::ArrayText(read_array_text(content, cursor))),
        b'<' | b'>' | b']' => {
            *cursor += 1;
            next_content_token(content, cursor)
        }
        _ => Some(ContentToken::Word(read_word(content, cursor))),
    }
}

fn read_array_text(content: &[u8], cursor: &mut usize) -> String {
    *cursor += 1;
    let mut text = String::new();
    while *cursor < content.len() {
        skip_space_and_comments(content, cursor);
        match content.get(*cursor).copied() {
            Some(b']') => {
                *cursor += 1;
                break;
            }
            Some(b'(') => text.push_str(&decode_pdf_bytes(&read_literal_string(content, cursor))),
            Some(b'<') if content.get(*cursor + 1) != Some(&b'<') => {
                text.push_str(&decode_pdf_bytes(&read_hex_string(content, cursor)));
            }
            Some(_) => {
                let _ = read_word(content, cursor);
            }
            None => break,
        }
    }
    text
}

fn read_literal_string(content: &[u8], cursor: &mut usize) -> Vec<u8> {
    *cursor += 1;
    let mut depth = 1usize;
    let mut output = Vec::new();
    while let Some(byte) = content.get(*cursor).copied() {
        *cursor += 1;
        match byte {
            b'\\' => {
                let Some(escaped) = content.get(*cursor).copied() else {
                    break;
                };
                *cursor += 1;
                match escaped {
                    b'n' => output.push(b'\n'),
                    b'r' => output.push(b'\r'),
                    b't' => output.push(b'\t'),
                    b'b' => output.push(0x08),
                    b'f' => output.push(0x0c),
                    b'(' | b')' | b'\\' => output.push(escaped),
                    b'\r' => {
                        if content.get(*cursor) == Some(&b'\n') {
                            *cursor += 1;
                        }
                    }
                    b'\n' => {}
                    b'0'..=b'7' => {
                        let mut value = escaped - b'0';
                        for _ in 0..2 {
                            match content.get(*cursor).copied() {
                                Some(next @ b'0'..=b'7') => {
                                    value = value.saturating_mul(8).saturating_add(next - b'0');
                                    *cursor += 1;
                                }
                                _ => break,
                            }
                        }
                        output.push(value);
                    }
                    _ => output.push(escaped),
                }
            }
            b'(' => {
                depth += 1;
                output.push(byte);
            }
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
                output.push(byte);
            }
            _ => output.push(byte),
        }
    }
    output
}

fn read_hex_string(content: &[u8], cursor: &mut usize) -> Vec<u8> {
    *cursor += 1;
    let mut nibbles = Vec::new();
    while let Some(byte) = content.get(*cursor).copied() {
        *cursor += 1;
        if byte == b'>' {
            break;
        }
        if byte.is_ascii_hexdigit() {
            nibbles.push(byte);
        }
    }
    if nibbles.len() % 2 == 1 {
        nibbles.push(b'0');
    }
    nibbles
        .chunks(2)
        .filter_map(|pair| {
            let text = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(text, 16).ok()
        })
        .collect()
}

fn read_word(content: &[u8], cursor: &mut usize) -> String {
    let start = *cursor;
    while let Some(byte) = content.get(*cursor).copied() {
        if is_pdf_delimiter(byte) || byte.is_ascii_whitespace() {
            break;
        }
        *cursor += 1;
    }
    // Guarantee forward progress: callers reach here parked on a stray delimiter
    // (e.g. ')', '{', '}') that no other arm consumes. Without advancing past it,
    // the tokenizer loops forever on malformed content streams. Consume that one
    // byte so the lone delimiter is returned as a (harmless) word token instead.
    if *cursor == start && start < content.len() {
        *cursor += 1;
    }
    String::from_utf8_lossy(&content[start..*cursor]).to_string()
}

fn skip_space_and_comments(content: &[u8], cursor: &mut usize) {
    loop {
        while content
            .get(*cursor)
            .is_some_and(|byte| byte.is_ascii_whitespace())
        {
            *cursor += 1;
        }
        if content.get(*cursor) != Some(&b'%') {
            break;
        }
        while content
            .get(*cursor)
            .is_some_and(|byte| *byte != b'\n' && *byte != b'\r')
        {
            *cursor += 1;
        }
    }
}

fn decode_pdf_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xfe, 0xff]) {
        return decode_utf16be(&bytes[2..]);
    }
    if bytes.starts_with(&[0xff, 0xfe]) {
        return decode_utf16le(&bytes[2..]);
    }
    if looks_like_utf16be(bytes) {
        return decode_utf16be(bytes);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes
            .iter()
            .filter_map(|byte| match *byte {
                0x09 | 0x0a | 0x0d => Some(*byte as char),
                0x20..=0x7e => Some(*byte as char),
                0xa0 => Some(' '),
                0x80..=0xff => Some(*byte as char),
                _ => None,
            })
            .collect(),
    }
}

fn looks_like_utf16be(bytes: &[u8]) -> bool {
    bytes.len() >= 4
        && bytes.len().is_multiple_of(2)
        && bytes
            .chunks(2)
            .take(8)
            .filter(|pair| pair.first() == Some(&0))
            .count()
            >= 2
}

fn decode_utf16be(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_utf16le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn normalize_extracted_text(text: &str) -> String {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn append_content_text(output: &mut String, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    if !output.is_empty() {
        output.push('\n');
    }
    output.push_str(text);
}

fn push_newline(output: &mut String) {
    if !output.ends_with('\n') {
        output.push('\n');
    }
}

fn is_pdf_operator(word: &str) -> bool {
    word.chars()
        .all(|ch| ch.is_ascii_alphabetic() || ch == '\'' || ch == '"')
}

fn is_pdf_delimiter(byte: u8) -> bool {
    matches!(byte, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}')
}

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
