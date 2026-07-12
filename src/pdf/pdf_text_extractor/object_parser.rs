use std::io::Read;

use flate2::read::ZlibDecoder;

use super::RawPdfObject;
use crate::pdf::pdf_importer::find_bytes;

pub(super) fn parse_indirect_objects(pdf_bytes: &[u8]) -> Vec<RawPdfObject> {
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

pub(super) fn is_page_object(body: &[u8]) -> bool {
    let text = String::from_utf8_lossy(body);
    (text.contains("/Type /Page") || text.contains("/Type/Page"))
        && !text.contains("/Type /Pages")
        && !text.contains("/Type/Pages")
}

pub(super) fn page_content_refs(body: &[u8]) -> Vec<(u32, u16)> {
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

pub(super) fn decoded_stream_for_object(object: &RawPdfObject) -> Option<Vec<u8>> {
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
