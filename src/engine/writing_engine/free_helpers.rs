fn search_index_from_document_pdf_text(document: &DocumentData) -> SearchIndex {
    let mut search_index = SearchIndex::default();
    for page in &document.pages {
        let Some(text) = page
            .pdf_text
            .as_ref()
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
        else {
            continue;
        };
        search_index.apply_ocr_result(OcrResult {
            page_id: page.page_id.clone(),
            block_id: "pdf_text".to_string(),
            text: text.to_string(),
            confidence: 1.0,
            bbox: Rect::new(0.0, 0.0, page.width, page.height),
            stroke_ids: Vec::new(),
        });
    }
    search_index
}

fn sample_eraser_path(start: Point, end: Point, radius: f32) -> Vec<Point> {
    let distance = start.distance_to(end);
    if !distance.is_finite() || distance <= f32::EPSILON {
        return vec![end];
    }

    let step = (radius * 0.6).max(2.0);
    // Clamp the sample count so degenerate/garbage coordinates (huge distance or
    // tiny scale) can't drive an unbounded allocation.
    let steps = ((distance / step).ceil().max(1.0) as usize).min(4096);
    (1..=steps)
        .map(|index| {
            let t = index as f32 / steps as f32;
            Point::new(
                start.x + (end.x - start.x) * t,
                start.y + (end.y - start.y) * t,
            )
        })
        .collect()
}
