use super::*;
use writing_engine::storage::page_data::PageData;

fn pen_stroke(id: &str, page_id: &str) -> Stroke {
    Stroke::new(
        id.to_string(),
        page_id.to_string(),
        ToolType::Pen,
        StrokeStyle::pen("#111111", 8.0),
        vec![
            StrokePoint::new(10.0, 20.0, 1),
            StrokePoint::new(90.0, 20.0, 2),
        ],
        1,
    )
}

#[allow(dead_code)]
fn page_ids(engine: &WritingEngine) -> Vec<String> {
    engine
        .document()
        .pages
        .iter()
        .map(|page| page.page_id.clone())
        .collect()
}

#[allow(dead_code)]
fn visible_page_ids(engine: &WritingEngine) -> Vec<String> {
    engine
        .document()
        .pages
        .iter()
        .filter(|page| !page.is_deleted)
        .map(|page| page.page_id.clone())
        .collect()
}

fn three_page_document() -> DocumentData {
    let mut document = DocumentData::new("document_001", "Page Editing", 720.0, 960.0);
    document.pages.push(PageData::new("page_002", 720.0, 960.0));
    document.pages.push(PageData::new("page_003", 720.0, 960.0));
    document
        .get_page_mut("page_002")
        .unwrap()
        .add_stroke(pen_stroke("stroke_0000000000000002", "page_002"));
    document
}

#[test]
fn cloned_as_deep_copies_content_under_a_new_identity() {
    let document = three_page_document();
    let source = document.get_page("page_002").unwrap();
    let copy = source.cloned_as("page_009");

    assert_eq!(copy.page_id, "page_009");
    assert_eq!(copy.strokes.len(), 1);
    assert_eq!(copy.strokes[0].page_id, "page_009", "strokes are re-stamped");
    assert_ne!(copy.strokes[0].stroke_id, source.strokes[0].stroke_id, "fresh stroke ids");
    assert_eq!(copy.strokes[0].points, source.strokes[0].points, "geometry is identical");
    assert_eq!((copy.width, copy.height), (source.width, source.height));
    assert!(copy.selected_stroke_ids.is_empty());
    assert!(!copy.is_deleted);
}
