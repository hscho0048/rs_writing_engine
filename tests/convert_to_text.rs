//! Engine-level tests for `WritingEngine::convert_strokes_to_text` (Workstream
//! E, Task 1). Builds pages directly (bypassing `commit_stroke`, like
//! `tests/scribble_erase.rs`'s `engine_with_word`), so the undo stack starts
//! empty and each test's own call is the only history entry under test.

use writing_engine::stroke::stroke::Stroke;
use writing_engine::stroke::stroke_point::StrokePoint;
use writing_engine::{RenderPacket, StrokeStyle, TextConversion, ToolType, WritingEngine};

fn ink_stroke(id: &str, x: f32) -> Stroke {
    let points = vec![
        StrokePoint::new(x, 100.0, 0),
        StrokePoint::new(x, 125.0, 4),
        StrokePoint::new(x, 150.0, 8),
    ];
    Stroke::new(
        id.to_string(),
        "page_001".to_string(),
        ToolType::Pen,
        StrokeStyle::pen("#000000", 4.0),
        points,
        0,
    )
}

fn text_stroke(id: &str, x: f32, y: f32, text: &str) -> Stroke {
    let points = vec![StrokePoint::new(x, y, 0)];
    let mut stroke = Stroke::new(
        id.to_string(),
        "page_001".to_string(),
        ToolType::Text,
        StrokeStyle::pen("#111111", 16.0),
        points,
        0,
    );
    stroke.text = Some(text.to_string());
    stroke
}

/// A fresh engine with a page holding 5 ink strokes: `line_1` (3 strokes) then
/// `line_2` (2 strokes), inserted directly so the undo stack starts empty.
fn engine_with_two_lines() -> (WritingEngine, Vec<String>, Vec<String>) {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    let line_1: Vec<String> = vec!["ink_1".into(), "ink_2".into(), "ink_3".into()];
    let line_2: Vec<String> = vec!["ink_4".into(), "ink_5".into()];
    {
        let page = engine
            .document_mut()
            .ensure_page("page_001", 1080.0, 1920.0);
        for (index, id) in line_1.iter().chain(line_2.iter()).enumerate() {
            page.add_stroke(ink_stroke(id, 100.0 + index as f32 * 10.0));
        }
    }
    (engine, line_1, line_2)
}

fn two_line_conversions(line_1: &[String], line_2: &[String]) -> Vec<TextConversion> {
    vec![
        TextConversion {
            stroke_ids: line_1.to_vec(),
            x: 10.0,
            y: 20.0,
            font_size: 18.0,
            color: "#111111".to_string(),
            text: "Hello".to_string(),
        },
        TextConversion {
            stroke_ids: line_2.to_vec(),
            x: 5.0,
            y: 80.0,
            font_size: 22.0,
            color: "#222222".to_string(),
            text: "World".to_string(),
        },
    ]
}

#[test]
fn converts_two_lines_deleting_five_strokes_and_adding_two_text_strokes() {
    let (mut engine, line_1, line_2) = engine_with_two_lines();
    let mut source_ids: Vec<String> = line_1.iter().chain(line_2.iter()).cloned().collect();
    source_ids.sort();

    let conversions = two_line_conversions(&line_1, &line_2);
    let packet = engine.convert_strokes_to_text("page_001", conversions);

    let mut deleted = packet.deleted_stroke_ids.clone();
    deleted.sort();
    assert_eq!(deleted, source_ids, "all 5 source strokes must be deleted");

    let page = engine.document().get_page("page_001").expect("page exists");
    assert_eq!(page.strokes.len(), 2, "only the 2 text strokes remain");

    let hello = page
        .strokes
        .iter()
        .find(|stroke| stroke.text.as_deref() == Some("Hello"))
        .expect("Hello text stroke exists");
    assert_eq!(hello.tool_type, ToolType::Text);
    assert_eq!(hello.points.len(), 1);
    assert_eq!(hello.points[0].x, 10.0);
    assert_eq!(hello.points[0].y, 20.0);
    assert_eq!(hello.style.width, 18.0);
    assert_eq!(hello.style.color, "#111111");

    let world = page
        .strokes
        .iter()
        .find(|stroke| stroke.text.as_deref() == Some("World"))
        .expect("World text stroke exists");
    assert_eq!(world.points[0].x, 5.0);
    assert_eq!(world.points[0].y, 80.0);
    assert_eq!(world.style.width, 22.0);
    assert_eq!(world.style.color, "#222222");
}

#[test]
fn undo_restores_original_strokes_in_z_order_and_removes_the_text() {
    let (mut engine, line_1, line_2) = engine_with_two_lines();
    let original_order: Vec<String> = line_1.iter().chain(line_2.iter()).cloned().collect();

    let conversions = two_line_conversions(&line_1, &line_2);
    engine.convert_strokes_to_text("page_001", conversions);

    engine.undo();

    let page = engine.document().get_page("page_001").expect("page exists");
    let restored: Vec<String> = page.strokes.iter().map(|s| s.stroke_id.clone()).collect();
    assert_eq!(
        restored, original_order,
        "undo must restore the exact original strokes in z-order"
    );
    assert!(
        page.strokes.iter().all(|s| s.tool_type != ToolType::Text),
        "the text strokes must be gone after undo"
    );
}

#[test]
fn redo_reapplies_the_conversion() {
    let (mut engine, line_1, line_2) = engine_with_two_lines();
    let conversions = two_line_conversions(&line_1, &line_2);
    engine.convert_strokes_to_text("page_001", conversions);

    engine.undo();
    engine.redo();

    let page = engine.document().get_page("page_001").expect("page exists");
    assert_eq!(page.strokes.len(), 2, "redo must re-apply the conversion");
    assert!(
        page.strokes
            .iter()
            .all(|stroke| stroke.tool_type == ToolType::Text),
        "only the text strokes must remain after redo"
    );
    let mut texts: Vec<String> = page
        .strokes
        .iter()
        .filter_map(|stroke| stroke.text.clone())
        .collect();
    texts.sort();
    assert_eq!(texts, vec!["Hello".to_string(), "World".to_string()]);
}

#[test]
fn text_ids_in_stroke_ids_are_ignored() {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    {
        let page = engine
            .document_mut()
            .ensure_page("page_001", 1080.0, 1920.0);
        page.add_stroke(ink_stroke("ink_1", 100.0));
        page.add_stroke(text_stroke("existing_text", 50.0, 50.0, "existing"));
    }

    let conversions = vec![TextConversion {
        stroke_ids: vec!["ink_1".to_string(), "existing_text".to_string()],
        x: 1.0,
        y: 2.0,
        font_size: 14.0,
        color: "#000000".to_string(),
        text: "Converted".to_string(),
    }];
    let packet = engine.convert_strokes_to_text("page_001", conversions);

    assert_eq!(
        packet.deleted_stroke_ids,
        vec!["ink_1".to_string()],
        "only the ink stroke is deleted; the text id is ignored"
    );

    let page = engine.document().get_page("page_001").expect("page exists");
    assert!(
        page.strokes.iter().any(|s| s.stroke_id == "existing_text"
            && s.text.as_deref() == Some("existing")),
        "the pre-existing text stroke must survive untouched"
    );
    assert!(
        page.strokes
            .iter()
            .any(|s| s.text.as_deref() == Some("Converted")),
        "the new text stroke must be added"
    );
    assert!(
        !page.strokes.iter().any(|s| s.stroke_id == "ink_1"),
        "the ink stroke must be gone"
    );
}

#[test]
fn empty_conversions_records_no_history() {
    let (mut engine, line_1, line_2) = engine_with_two_lines();
    let original_order: Vec<String> = line_1.iter().chain(line_2.iter()).cloned().collect();

    let packet: RenderPacket = engine.convert_strokes_to_text("page_001", Vec::new());

    assert!(packet.render_items.is_empty());
    assert!(packet.deleted_stroke_ids.is_empty());
    assert!(!engine.can_undo(), "no history must be recorded");

    let page = engine.document().get_page("page_001").expect("page exists");
    let unchanged: Vec<String> = page.strokes.iter().map(|s| s.stroke_id.clone()).collect();
    assert_eq!(unchanged, original_order, "the page must be untouched");
}

#[test]
fn reconverting_already_converted_ids_adds_nothing_and_records_no_history() {
    let (mut engine, line_1, line_2) = engine_with_two_lines();
    let original_order: Vec<String> = line_1.iter().chain(line_2.iter()).cloned().collect();
    engine.convert_strokes_to_text("page_001", two_line_conversions(&line_1, &line_2));

    let packet = engine.convert_strokes_to_text("page_001", two_line_conversions(&line_1, &line_2));

    assert!(packet.render_items.is_empty(), "no orphan/duplicate text stroke");
    assert!(packet.deleted_stroke_ids.is_empty());
    let page = engine.document().get_page("page_001").expect("page exists");
    assert_eq!(page.strokes.len(), 2, "still only the first pass's 2 text strokes");

    // Only the first conversion is on the undo stack.
    engine.undo();
    assert!(!engine.can_undo(), "the second call must record no history");
    let page = engine.document().get_page("page_001").expect("page exists");
    let restored: Vec<String> = page.strokes.iter().map(|s| s.stroke_id.clone()).collect();
    assert_eq!(restored, original_order);
}

#[test]
fn host_input_is_sanitized() {
    let (mut engine, line_1, line_2) = engine_with_two_lines();
    let conversion = |ids: &[String], x: f32, y: f32, font_size: f32, text: &str| TextConversion {
        stroke_ids: ids.to_vec(),
        x,
        y,
        font_size,
        color: "#000000".to_string(),
        text: text.to_string(),
    };

    // Bad font sizes only: every conversion is skipped, nothing changes.
    let packet = engine.convert_strokes_to_text(
        "page_001",
        vec![
            conversion(&line_1, 1.0, 1.0, f32::NAN, "nan"),
            conversion(&line_2, 1.0, 1.0, -10.0, "neg"),
        ],
    );
    assert!(packet.render_items.is_empty());
    assert!(packet.deleted_stroke_ids.is_empty());
    assert!(!engine.can_undo(), "all-skipped conversion records no history");
    assert_eq!(engine.document().get_page("page_001").unwrap().strokes.len(), 5);

    // NaN coordinates clamp to 0, oversized font clamps to 200, a skipped
    // conversion leaves its own ink alone.
    engine.convert_strokes_to_text(
        "page_001",
        vec![
            conversion(&line_1, f32::NAN, f32::INFINITY, 500.0, "big"),
            conversion(&line_2, 1.0, 1.0, f32::NAN, "nan"),
        ],
    );
    let page = engine.document().get_page("page_001").unwrap();
    let big = page
        .strokes
        .iter()
        .find(|s| s.text.as_deref() == Some("big"))
        .expect("valid conversion added");
    assert_eq!(big.points[0].x, 0.0);
    assert!(big.points[0].y.is_finite());
    assert_eq!(big.style.width, 200.0);
    assert!(!page.strokes.iter().any(|s| s.text.as_deref() == Some("nan")));
    for id in &line_2 {
        assert!(page.strokes.iter().any(|s| &s.stroke_id == id), "skipped conversion's ink kept");
    }
}
