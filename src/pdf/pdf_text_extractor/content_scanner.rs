use super::string_decoder::{decode_pdf_bytes, is_pdf_delimiter, is_pdf_operator, push_newline};
use super::ContentToken;

pub(super) fn extract_text_from_content(content: &[u8]) -> String {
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
