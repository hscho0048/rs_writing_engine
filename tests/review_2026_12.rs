//! One regression test per fixed item of the 2026-12-22 code review
//! (docs/code-review-2026-12-22.md); names carry the item ids.

use writing_engine::{
    InputEvent, InputEventType, PdfExportOptions, PointerType, ToolType, WorkspaceEngine,
    WritingEngine,
};

use InputEventType::{PointerDown as Down, PointerMove as Move, PointerUp as Up};

fn engine() -> WritingEngine {
    WritingEngine::new("doc", "Review", 1080.0, 1920.0)
}

fn event(kind: InputEventType, x: f32, y: f32, ts: u64) -> InputEvent {
    InputEvent::new(kind, "doc", "page_001", 1, PointerType::Pen, x, y, ts)
}

/// A straight pen stroke from (x0, y) to (x1, y); returns its id.
fn draw(engine: &mut WritingEngine, x0: f32, x1: f32, y: f32) -> String {
    let tool = engine.current_tool().clone();
    if !tool.is_writing_tool() {
        engine.set_tool(ToolType::Pen);
    }
    engine.handle_pointer_event(event(Down, x0, y, 1));
    engine.handle_pointer_event(event(Move, (x0 + x1) / 2.0, y, 2));
    let packet = engine.handle_pointer_event(event(Up, x1, y, 3));
    packet.render_items[0].stroke_id.clone()
}

fn ids(engine: &WritingEngine) -> Vec<String> {
    engine.document().pages[0]
        .strokes
        .iter()
        .map(|stroke| stroke.stroke_id.clone())
        .collect()
}

fn drag_eraser(engine: &mut WritingEngine, mode: writing_engine::EraserMode, from: (f32, f32), to: (f32, f32)) {
    engine.set_tool(ToolType::Eraser);
    let send = |engine: &mut WritingEngine, kind, t: f32| {
        let mut e = event(kind, from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t, 100);
        e.eraser_mode = mode.clone();
        engine.handle_pointer_event(e);
    };
    send(engine, Down, 0.0);
    for step in 1..=20 {
        send(engine, Move, step as f32 / 20.0);
    }
    send(engine, Up, 1.0);
}

// 심21
#[test]
fn sim21_one_eraser_drag_is_one_undo_step() {
    for mode in [writing_engine::EraserMode::Stroke, writing_engine::EraserMode::Partial] {
        let mut engine = engine();
        for y in [100.0, 200.0, 300.0] {
            draw(&mut engine, 100.0, 400.0, y);
        }
        let before = ids(&engine);
        // Starts on empty paper, so the drag's first recorded hit is mid-gesture.
        drag_eraser(&mut engine, mode.clone(), (250.0, 20.0), (250.0, 350.0));
        assert_ne!(ids(&engine), before);

        engine.undo();
        assert_eq!(ids(&engine), before, "{mode:?}");
        engine.undo();
        assert_eq!(ids(&engine), before[..2], "earlier history survives");

        engine.redo();
        engine.redo();
        assert_ne!(ids(&engine), before);
        engine.undo();
        assert_eq!(ids(&engine), before);
    }
}

fn place_text(engine: &mut WritingEngine, x: f32, y: f32) -> String {
    engine.set_tool(ToolType::Text);
    let packet = engine.handle_pointer_event(event(Down, x, y, 1));
    engine.handle_pointer_event(event(Up, x, y, 2));
    packet.render_items[0].stroke_id.clone()
}

fn text_of(engine: &WritingEngine) -> Vec<Option<String>> {
    engine.document().pages[0]
        .strokes
        .iter()
        .map(|stroke| stroke.text.clone())
        .collect()
}

// 심22, 심23
#[test]
fn sim22_23_typed_text_survives_undo_redo_and_edits_are_undoable() {
    let mut engine = engine();
    let id = place_text(&mut engine, 100.0, 100.0);
    let type_text = |engine: &mut WritingEngine, text: &str| {
        engine.set_stroke_text("page_001", &id, Some(text.to_string()), None, None, None);
    };

    type_text(&mut engine, "hello");
    engine.undo();
    assert!(text_of(&engine).is_empty());
    engine.redo();
    assert_eq!(text_of(&engine), [Some("hello".to_string())]);

    type_text(&mut engine, "changed");
    engine.undo();
    assert_eq!(text_of(&engine), [Some("hello".to_string())]);
    // An unchanged commit must not wipe the redo stack.
    type_text(&mut engine, "hello");
    assert!(engine.can_redo());
    engine.redo();
    assert_eq!(text_of(&engine), [Some("changed".to_string())]);
}

fn pdf_string(engine: &WritingEngine) -> String {
    let bytes = engine.export_pdf(PdfExportOptions::default()).unwrap();
    String::from_utf8_lossy(&bytes).into_owned()
}

// 심24
#[test]
fn sim24_pdf_keeps_non_hex_ink_colours() {
    for colour in ["oklch(0.78 0.14 25)", "rgba(200, 30, 30, 0.9)", "#c81e1e"] {
        let mut engine = engine();
        let mut style = WritingEngine::default_style_for_tool(&ToolType::Pen);
        style.color = colour.to_string();
        engine.set_style(style);
        draw(&mut engine, 100.0, 400.0, 100.0);
        let pdf = pdf_string(&engine);
        assert!(
            !pdf.contains("\n0 0 0 rg\n") && !pdf.contains("\n0 0 0 RG\n"),
            "{colour} printed black"
        );
    }
}

// 보115, 낮134, 낮150
#[test]
fn bo115_merged_eraser_batch_never_re_adds_a_piece_it_cut_again() {
    let mut workspace = WorkspaceEngine::new();
    workspace.open_new_document("doc", "Review", 1080.0, 1920.0).unwrap();
    let engine = workspace.engine_mut("doc").unwrap();
    draw(engine, 100.0, 700.0, 100.0);
    engine.set_tool(ToolType::Eraser);
    let batch = vec![
        event(Down, 250.0, 100.0, 10),
        // Cuts again what the down created.
        event(Move, 450.0, 100.0, 11),
        event(Move, 600.0, 100.0, 12),
    ];
    let packet = workspace.handle_pointer_events(batch).unwrap();
    assert!(!packet.render_items.is_empty());
    for item in &packet.render_items {
        assert!(
            !packet.deleted_stroke_ids.contains(&item.stroke_id),
            "{} is both added and deleted",
            item.stroke_id
        );
    }
}

fn current_page_after_undo(engine: &mut WritingEngine) -> String {
    engine.undo().page_id
}

// 보105
#[test]
fn bo105_undoing_an_added_page_returns_to_where_the_user_was() {
    let mut engine = engine();
    for page in ["p2", "p3", "p4"] {
        engine.add_page(page, 1080.0, 1920.0);
    }
    engine.set_current_page("p2");

    engine.add_page("appended", 1080.0, 1920.0);
    assert_eq!(current_page_after_undo(&mut engine), "p2");
    engine.insert_page_after(Some("p2"), "inserted", 1080.0, 1920.0);
    assert_eq!(current_page_after_undo(&mut engine), "p2");
    engine.duplicate_page("p2", "copy").unwrap();
    assert_eq!(current_page_after_undo(&mut engine), "p2");

    // Redoing a delete of the page being viewed lands next to it.
    engine.soft_delete_pages(&["p3".to_string()]);
    engine.undo();
    engine.set_current_page("p3");
    assert_eq!(engine.redo().page_id, "p2");
}

// 보106
#[test]
fn bo106_previous_tool_writes_with_the_users_style() {
    let mut engine = engine();
    let mut red = WritingEngine::default_style_for_tool(&ToolType::Ballpoint);
    red.color = "#ff0000".to_string();
    engine.set_tool(ToolType::Ballpoint);
    engine.set_style(red);
    engine.set_tool(ToolType::Highlighter);

    for (kind, x) in [(Down, 100.0), (Up, 300.0)] {
        let mut e = event(kind, x, 100.0, 1);
        e.temporary_tool_type = Some(ToolType::Ballpoint);
        engine.handle_pointer_event(e);
    }
    assert_eq!(engine.document().pages[0].strokes[0].style.color, "#ff0000");
}

fn touch(kind: InputEventType, x: f32, contact: f32, ts: u64) -> InputEvent {
    let mut e = InputEvent::new(kind, "doc", "page_001", 7, PointerType::Touch, x, 100.0, ts);
    e.allow_touch_drawing = true;
    e.contact_width = Some(contact);
    e.contact_height = Some(contact);
    e
}

// 보107, 보109
#[test]
fn bo107_109_a_finger_stroke_survives_a_contact_that_widens() {
    let mut engine = engine();
    engine.handle_pointer_event(touch(Down, 100.0, 40.0, 1));
    engine.handle_pointer_event(touch(Move, 200.0, 70.0, 2));
    engine.handle_pointer_event(touch(Up, 300.0, 70.0, 3));
    let strokes = &engine.document().pages[0].strokes;
    assert_eq!(strokes.len(), 1);
    assert_eq!(strokes[0].points.len(), 3);
}

// 낮135
#[test]
fn nat135_a_rejected_palm_does_not_erase_on_its_later_events() {
    let mut engine = engine();
    draw(&mut engine, 100.0, 400.0, 100.0);
    engine.set_tool(ToolType::Eraser);
    engine.handle_pointer_event(touch(Down, 200.0, 90.0, 5_000));
    engine.handle_pointer_event(touch(Move, 250.0, 40.0, 5_001));
    engine.handle_pointer_event(touch(Up, 300.0, 40.0, 5_002));
    assert_eq!(engine.document().pages[0].strokes.len(), 1);
}

fn lasso(engine: &mut WritingEngine, corners: [(f32, f32); 4]) -> Vec<String> {
    engine.set_tool(ToolType::Lasso);
    engine.handle_pointer_event(event(Down, corners[0].0, corners[0].1, 10));
    for (x, y) in &corners[1..] {
        engine.handle_pointer_event(event(Move, *x, *y, 11));
    }
    engine
        .handle_pointer_event(event(Up, corners[0].0, corners[0].1, 12))
        .selected_stroke_ids
}

// 보116
#[test]
fn bo116_lasso_inside_a_frame_does_not_take_the_frame() {
    let mut engine = engine();
    let ring = [(100.0, 100.0), (500.0, 100.0), (500.0, 500.0), (100.0, 500.0), (100.0, 100.0)];
    for (index, (x, y)) in ring.iter().enumerate() {
        let kind = match index {
            0 => Down,
            4 => Up,
            _ => Move,
        };
        engine.handle_pointer_event(event(kind, *x, *y, index as u64 + 1));
    }
    let inner = draw(&mut engine, 280.0, 320.0, 300.0);
    let selected = lasso(&mut engine, [(250.0, 250.0), (350.0, 250.0), (350.0, 350.0), (250.0, 350.0)]);
    assert_eq!(selected, [inner]);
}

// 보108
#[test]
fn bo108_text_is_hit_over_its_glyphs_not_only_at_the_anchor() {
    let mut engine = engine();
    let id = place_text(&mut engine, 100.0, 100.0);
    engine.set_stroke_text("page_001", &id, Some("a long line of typed text".into()), None, None, None);

    let selected = lasso(&mut engine, [(250.0, 90.0), (300.0, 90.0), (300.0, 130.0), (250.0, 130.0)]);
    assert_eq!(selected, std::slice::from_ref(&id));

    // Ink beside the anchor goes; the text box stays.
    draw(&mut engine, 40.0, 70.0, 105.0);
    drag_eraser(&mut engine, writing_engine::EraserMode::Partial, (60.0, 90.0), (60.0, 120.0));
    assert!(ids(&engine).contains(&id));

    drag_eraser(&mut engine, writing_engine::EraserMode::Partial, (260.0, 80.0), (260.0, 140.0));
    assert!(!ids(&engine).contains(&id));
}

fn export_with_template(engine: &WritingEngine, template: &str) -> String {
    let options = PdfExportOptions {
        template: Some(template.to_string()),
        ..PdfExportOptions::default()
    };
    String::from_utf8_lossy(&engine.export_pdf(options).unwrap()).into_owned()
}

// 보111
#[test]
fn bo111_pdf_ruling_is_spaced_from_the_top() {
    let mut engine = WritingEngine::new("doc", "Letter", 720.0, 932.0);
    // Screen rows are at 0, 20, 40 … from the top: 932, 912 … in PDF space.
    let grid = export_with_template(&engine, "grid");
    assert!(grid.contains("0 912 m 720 912 l S"), "row at 20 from the top");
    assert!(!grid.contains("0 20 m 720 20 l S"), "anchored to the bottom");

    engine.document_mut().pages[0].template_options =
        Some(serde_json::json!({ "lineSpacing": 2.0 }));
    assert!(export_with_template(&engine, "grid").contains("0 892 m 720 892 l S"));
    // Lined: 44, then 44 + 56 from the top.
    assert!(export_with_template(&engine, "lined").contains("44 832 m 720 832 l S"));
}

// 보112
#[test]
fn bo112_pdf_paints_the_first_pages_paper_on_every_page() {
    let mut engine = engine();
    engine.document_mut().pages[0].template_options =
        Some(serde_json::json!({ "backgroundColor": "#111111", "centerLine": true }));
    engine.add_page("p2", 1080.0, 1920.0);
    let pdf = export_with_template(&engine, "blank");
    let paper = "0.067 0.067 0.067 rg\n0 0 1080 1920 re";
    assert_eq!(pdf.matches(paper).count(), 2);
    assert_eq!(pdf.matches("540 0 m 540 1920 l S").count(), 2);
    assert!(
        !export_with_template(&engine, "grid").contains("0.82 0.85 0.88 RG"),
        "light ruling on black paper"
    );
}

// 보113
#[test]
fn bo113_pdf_keeps_each_ink_opacity() {
    let mut engine = engine();
    let mut style = WritingEngine::default_style_for_tool(&ToolType::Pen);
    style.opacity = 0.2;
    engine.set_style(style);
    draw(&mut engine, 100.0, 400.0, 100.0);
    engine.set_tool(ToolType::Pencil);
    draw(&mut engine, 100.0, 400.0, 200.0);
    let pdf = pdf_string(&engine);
    assert!(pdf.contains("/GSa20 << /Type /ExtGState /CA 0.200 /ca 0.200 >>"), "{pdf}");
    assert!(pdf.contains("/GSa20 gs"));
    // Pencil: its opacity thinned by the grain, multiplied.
    assert!(pdf.contains("/GSm48 gs") && pdf.contains("/BM /Multiply"), "{pdf}");
}

// 보110
#[test]
fn bo110_hidden_ocr_text_has_a_unicode_font() {
    let mut engine = engine();
    engine.apply_ocr_result(writing_engine::OcrResult {
        page_id: "page_001".to_string(),
        block_id: "line".to_string(),
        text: "강의 note".to_string(),
        confidence: 1.0,
        bbox: writing_engine::geometry::Rect::new(100.0, 100.0, 300.0, 40.0),
        stroke_ids: Vec::new(),
    });
    let pdf = pdf_string(&engine);
    assert!(pdf.contains("<AC15C7580020006E006F00740065> Tj"), "no BOM, UTF-16BE: {pdf}");
    assert!(pdf.contains("/Subtype /Type0") && pdf.contains("/ToUnicode"));
    assert!(pdf.contains("/Encoding /Identity-H"));
    assert!(!pdf.contains("/Helvetica"));
}

#[test]
fn bo114_long_looping_stroke_keeps_its_loops() {
    use writing_engine::render::ink_path::{variable_width_ribbon, InkPoint};
    // Loops 30 units tall over about 2500 units of arc.
    let points: Vec<InkPoint> = (0..=1570)
        .map(|i| {
            let t = i as f64 * 0.1;
            InkPoint { x: 20.0 + 8.0 * t + 15.0 * t.sin(), y: 115.0 - 15.0 * t.cos(), width: 3.0 }
        })
        .collect();
    let ribbon = variable_width_ribbon(&points, 3.0).expect("a ribbon");
    let corners: Vec<(f64, f64)> = ribbon
        .d
        .split(['M', 'L', 'Z'])
        .filter_map(|pair| pair.split_once(','))
        .map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap()))
        .collect();
    for top in points.iter().filter(|p| p.y > 129.95) {
        let gap = corners
            .iter()
            .map(|(x, y)| (x - top.x).hypot(y - top.y))
            .fold(f64::INFINITY, f64::min);
        assert!(gap < 2.5, "loop top at x={} is cut off by {gap}", top.x);
    }
}

#[test]
fn nat148_ribbon_reaches_the_pen_up_point() {
    use writing_engine::render::ink_path::{variable_width_ribbon, InkPoint};
    let point = |x: f64| InkPoint { x, y: 40.0, width: 3.0 };
    let ribbon = variable_width_ribbon(&[point(0.0), point(50.0)], 3.0).expect("a ribbon");
    // The last join disc is the end cap: `M{cx - r},{cy}A{r},...`.
    let cap = ribbon.joins.rsplit('M').next().unwrap();
    let (left, rest) = cap.split_once(',').unwrap();
    let radius = rest.split_once('A').unwrap().1.split_once(',').unwrap().0;
    let centre = left.parse::<f64>().unwrap() + radius.parse::<f64>().unwrap();
    assert!((centre - 50.0).abs() < 0.02, "the ink stops at x={centre}");
}

#[test]
fn bo117_a_note_from_a_newer_build_is_refused() {
    use writing_engine::storage::document_data::{is_newer_storage_version, STORAGE_VERSION};
    let saved = engine().save_document_json().unwrap();
    assert!(WritingEngine::load_document_json(&saved).is_ok());
    let newer = saved.replace(
        &format!("\"storage_version\":\"{STORAGE_VERSION}\""),
        "\"storage_version\":\"1.10.0\"",
    );
    assert!(WritingEngine::load_document_json(&newer).is_err());
    assert!(!is_newer_storage_version("1.0") && !is_newer_storage_version(""));
    assert!(is_newer_storage_version("2") && is_newer_storage_version("1.0.1"));
}

#[test]
fn nat136_a_correction_survives_an_erase_and_its_undo() {
    use writing_engine::{geometry::Rect, OcrResult, SearchQuery};
    let mut engine = engine();
    let first = draw(&mut engine, 100.0, 120.0, 100.0);
    let second = draw(&mut engine, 130.0, 150.0, 100.0);
    engine.apply_ocr_result(OcrResult {
        page_id: "page_001".into(),
        block_id: "local_ai_line_0".into(),
        text: "corrected".into(),
        confidence: 1.0,
        bbox: Rect::new(100.0, 90.0, 50.0, 20.0),
        stroke_ids: vec![first, second],
    });
    drag_eraser(&mut engine, writing_engine::EraserMode::Stroke, (140.0, 90.0), (140.0, 110.0));
    let rest = engine.next_unindexed_handwriting_line("page_001").expect("the remainder is read");
    assert!(engine.apply_handwriting_line(&rest, "guess"));
    assert!(engine.search_handwriting_with_query(SearchQuery::new("corrected")).is_empty());

    engine.undo();
    assert!(engine.next_unindexed_handwriting_line("page_001").is_none());
    assert_eq!(engine.search_handwriting_with_query(SearchQuery::new("corrected")).len(), 1);
    assert!(engine.search_handwriting_with_query(SearchQuery::new("guess")).is_empty());
}

fn page_order(engine: &WritingEngine) -> Vec<String> {
    let pages = engine.document().pages.iter().filter(|page| !page.is_deleted);
    pages.map(|page| page.page_id.clone()).collect()
}

#[test]
fn nat137_nat138_a_duplicated_pdf_page_is_searchable_at_once() {
    use writing_engine::{DocumentData, SearchQuery};
    let mut document = DocumentData::new("doc", "Review", 1080.0, 1920.0);
    document.pages[0].pdf_text = Some("printed words".into());
    let mut engine = WritingEngine::from_document(document);
    engine.duplicate_page("page_001", "copy").unwrap();
    assert_eq!(engine.search_handwriting_with_query(SearchQuery::new("printed")).len(), 2);
}

#[test]
fn nat139_nat141_undoing_page_moves_and_deletes_restores_the_order() {
    let mut engine = engine();
    engine.insert_page_after(Some("page_001"), "b", 1080.0, 1920.0).unwrap();
    engine.insert_page_after(Some("b"), "c", 1080.0, 1920.0).unwrap();
    let original = page_order(&engine);
    engine.soft_delete_pages(&["b".into()]);

    // A move that lands where the page already is leaves the deleted slot alone.
    assert!(engine.reorder_page("page_001", 0));
    // A real move across the deleted slot, undone, then the delete undone.
    assert!(engine.reorder_page("page_001", 1));
    engine.undo();
    engine.undo();
    assert_eq!(page_order(&engine), original);
}

#[test]
fn nat140_redoing_a_page_delete_mid_stroke_drops_the_stroke() {
    let mut engine = engine();
    engine.insert_page_after(Some("page_001"), "p2", 1080.0, 1920.0).unwrap();
    engine.soft_delete_pages(&["p2".into()]);
    engine.undo();
    let on_p2 = |kind, ts| InputEvent::new(kind, "doc", "p2", 1, PointerType::Pen, 100.0, 100.0, ts);
    engine.handle_pointer_event(on_p2(Down, 1_000));
    assert_eq!(engine.redo().discarded_stroke_ids.len(), 1);
    engine.handle_pointer_event(on_p2(Up, 1_010));
    assert_eq!(page_order(&engine), ["page_001"]);
}

#[test]
fn bo27_undo_with_the_pen_down_drops_only_that_stroke() {
    let mut engine = engine();
    let first = draw(&mut engine, 100.0, 200.0, 100.0);
    draw(&mut engine, 100.0, 200.0, 200.0);
    engine.undo();
    engine.handle_pointer_event(event(Down, 100.0, 300.0, 5_000));
    assert_eq!(engine.undo().discarded_stroke_ids.len(), 1);
    engine.handle_pointer_event(event(Up, 200.0, 300.0, 5_010));
    assert_eq!(ids(&engine), [first]);
    assert!(engine.can_redo());
}

#[test]
fn nat142_undoing_a_delete_resends_the_page_in_its_real_order() {
    let mut engine = engine();
    let first = draw(&mut engine, 100.0, 200.0, 100.0);
    draw(&mut engine, 100.0, 200.0, 300.0);
    drag_eraser(&mut engine, writing_engine::EraserMode::Stroke, (150.0, 90.0), (150.0, 110.0));
    let packet = engine.undo();
    assert!(packet.full_redraw);
    assert_eq!(packet.render_items[0].stroke_id, first);
}

#[test]
fn nat143_undoing_a_wiped_out_stroke_keeps_it_underneath() {
    let mut engine = engine();
    draw(&mut engine, 100.0, 102.0, 100.0);
    draw(&mut engine, 100.0, 200.0, 300.0);
    let original = ids(&engine);
    drag_eraser(&mut engine, writing_engine::EraserMode::Partial, (101.0, 80.0), (101.0, 120.0));
    assert_eq!(ids(&engine), original[1..], "the short stroke is wiped out");
    engine.undo();
    assert_eq!(ids(&engine), original);
}

#[test]
fn nat147_a_held_arrow_key_is_one_undo_step() {
    let mut engine = engine();
    draw(&mut engine, 100.0, 200.0, 100.0);
    lasso(&mut engine, [(50.0, 50.0), (250.0, 50.0), (250.0, 150.0), (50.0, 150.0)]);
    let left = |engine: &WritingEngine| engine.document().pages[0].strokes[0].points[0].x;
    for ts in [10_000, 10_100, 10_200, 20_000] {
        engine.translate_selection("page_001", 10.0, 0.0, ts);
    }
    assert_eq!(left(&engine), 140.0);
    engine.undo();
    assert_eq!(left(&engine), 130.0);
    engine.undo();
    assert_eq!(left(&engine), 100.0);
    engine.redo();
    assert_eq!(left(&engine), 130.0);
}

#[test]
fn nat144_erasing_keeps_epoch_timestamps_to_the_millisecond() {
    let mut engine = engine();
    let start = 1_766_380_000_000;
    engine.handle_pointer_event(event(Down, 100.0, 100.0, start));
    engine.handle_pointer_event(event(Move, 150.0, 100.0, start + 40));
    engine.handle_pointer_event(event(Up, 200.0, 100.0, start + 80));
    drag_eraser(&mut engine, writing_engine::EraserMode::Partial, (150.0, 80.0), (150.0, 120.0));
    let strokes = &engine.document().pages[0].strokes;
    assert_eq!(strokes.len(), 2);
    let times = strokes.iter().flat_map(|stroke| stroke.points.iter().map(|p| p.timestamp));
    assert!(times.into_iter().all(|t| (start..=start + 80).contains(&t)));
}

#[cfg(feature = "reference-renderer")]
#[test]
fn nat145_an_unallocatable_render_size_is_refused() {
    use writing_engine::render::reference::output_fits;
    assert!(output_fits(1080.0, 1920.0, 4.0));
    assert!(!output_fits(1080.0, 1920.0, 10_000.0));
}

#[test]
fn nat149_the_wet_pencil_opacity_is_the_whole_strokes() {
    let mut engine = engine();
    engine.set_tool(ToolType::Pencil);
    let mut style = WritingEngine::default_style_for_tool(&ToolType::Pencil);
    style.tilt_enabled = true;
    style.tilt_dynamics = true;
    engine.set_style(style);
    let mut wet = 0.0;
    // Upright for most of the stroke, laid on its side for the tail.
    for i in 0..30u16 {
        let kind = if i == 0 { Down } else { Move };
        let mut at = event(kind, 100.0 + 5.0 * f32::from(i), 100.0, 1_000 + u64::from(i));
        at.tilt_x = Some(if i < 20 { 0.0 } else { 70.0 });
        at.tilt_y = Some(0.0);
        let packet = engine.handle_pointer_event(at);
        wet = packet.render_items.first().map_or(wet, |item| item.opacity);
    }
    let mut lift = event(Up, 245.0, 100.0, 1_030);
    lift.tilt_x = Some(70.0);
    lift.tilt_y = Some(0.0);
    let committed = engine.handle_pointer_event(lift).render_items[0].opacity;
    assert!((wet - committed).abs() < 0.01, "wet {wet}, committed {committed}");
}

#[test]
fn sim2_sim15_a_page_the_old_pdf_reader_left_empty_is_read_again() {
    use writing_engine::DocumentData;
    let mut document = DocumentData::new("doc", "Review", 1080.0, 1920.0);
    document.pdf_text_reader = 2;
    document.pages[0].background = Some("pdf://pdf_1#page=1".into());
    document.pages[0].pdf_text = Some(String::new());
    assert_eq!(document.pdf_pages_to_read(), [1]);
}

/// The screen draws every highlight under the ink; the PDF must match.
#[test]
fn pdf_draws_highlights_under_ink_written_before_them() {
    let mut engine = engine();
    draw(&mut engine, 100.0, 300.0, 100.0);
    engine.set_tool(ToolType::Highlighter);
    engine.set_style(WritingEngine::default_style_for_tool(&ToolType::Highlighter));
    draw(&mut engine, 100.0, 300.0, 100.0);
    let pdf = pdf_string(&engine);
    let ink = &pdf[pdf.find("% inkdesk:ink").unwrap()..];
    let multiply = ink.find("/GSHighlight gs").expect("the highlight multiplies");
    let normal = ink.find("/GSNormal gs").expect("the pen stroke");
    assert!(multiply < normal, "highlight at {multiply}, ink at {normal}");
}

#[test]
fn bo105_undo_returns_to_a_page_that_was_only_scrolled_to() {
    let mut engine = engine();
    for page in ["p2", "p3", "p4"] {
        engine.add_page(page, 1080.0, 1920.0);
    }
    engine.set_current_page("page_001");

    engine.add_page_viewing("appended", 1080.0, 1920.0, Some("p3"));
    assert_eq!(current_page_after_undo(&mut engine), "p3");
    engine.set_current_page("page_001");
    engine.insert_page_after(Some("p3"), "inserted", 1080.0, 1920.0);
    assert_eq!(current_page_after_undo(&mut engine), "p3");
    engine.set_current_page("page_001");
    engine.duplicate_page("p3", "copy").unwrap();
    assert_eq!(current_page_after_undo(&mut engine), "p3");

    // Redoing a delete shows the page next to the deleted one.
    engine.set_current_page("page_001");
    engine.soft_delete_pages(&["p3".to_string()]);
    engine.undo();
    assert_eq!(engine.redo().page_id, "p2");
}

#[test]
fn bo106_a_reopened_note_is_given_the_previous_tools_style() {
    let mut engine = engine();
    let mut red = WritingEngine::default_style_for_tool(&ToolType::Ballpoint);
    red.color = "#ff0000".to_string();
    engine.set_tool(ToolType::Highlighter);
    engine.remember_tool_style(ToolType::Ballpoint, red);
    assert_eq!(engine.current_tool(), &ToolType::Highlighter);

    for (kind, x) in [(Down, 100.0), (Up, 300.0)] {
        let mut e = event(kind, x, 100.0, 1);
        e.temporary_tool_type = Some(ToolType::Ballpoint);
        engine.handle_pointer_event(e);
    }
    assert_eq!(engine.document().pages[0].strokes[0].style.color, "#ff0000");
}

#[test]
fn nat142_partial_erase_and_its_redo_send_the_page_in_its_real_order() {
    let mut engine = engine();
    let blue = draw(&mut engine, 100.0, 400.0, 100.0);
    let red = draw(&mut engine, 100.0, 400.0, 300.0);
    engine.set_tool(ToolType::Eraser);
    let send = |engine: &mut WritingEngine, kind, y| {
        let mut e = event(kind, 250.0, y, 100);
        e.eraser_mode = writing_engine::EraserMode::Partial;
        engine.handle_pointer_event(e)
    };
    send(&mut engine, Down, 80.0);
    send(&mut engine, Move, 120.0);
    let order = |packet: &writing_engine::RenderPacket| -> Vec<String> {
        packet.render_items.iter().map(|item| item.stroke_id.clone()).collect()
    };
    send(&mut engine, Up, 120.0);
    let pieces = ids(&engine);
    assert_eq!(pieces.len(), 3);
    assert_eq!(pieces[2], red);

    engine.undo();
    assert_eq!(ids(&engine), [blue, red]);
    let redone = engine.redo();
    assert!(redone.full_redraw);
    assert_eq!(order(&redone), pieces);
}

#[test]
fn bo59_bo112_highlighter_and_pencil_stay_visible_on_dark_paper() {
    let export = |paper: &str, include_background| {
        let mut engine = engine();
        engine.document_mut().pages[0].template_options =
            Some(serde_json::json!({ "backgroundColor": paper }));
        for (tool, y) in [(ToolType::Highlighter, 100.0), (ToolType::Pencil, 200.0)] {
            engine.set_tool(tool);
            draw(&mut engine, 100.0, 400.0, y);
        }
        let options = PdfExportOptions { include_background, ..Default::default() };
        String::from_utf8_lossy(&engine.export_pdf(options).unwrap()).into_owned()
    };
    let multiplies = |pdf: &str| {
        pdf.lines().any(|line| line.starts_with("/GSm") && line.ends_with(" gs"))
    };

    let dark = export("#111111", true);
    assert!(!dark.lines().any(|line| line.ends_with(" gs")
        && (line.starts_with("/GSm") || line.starts_with("/GSHighlight"))));
    assert!(dark.contains("% inkdesk:template"));
    // White paper, and no paper at all, keep multiply.
    for pdf in [export("#ffffff", true), export("#111111", false)] {
        assert!(multiplies(&pdf));
    }
}

#[test]
fn engine1_erase_lift_restores_order_without_sending_the_page() {
    let mut engine = engine();
    let pen = |engine: &mut WritingEngine, color: &str, from: (f32, f32), to: (f32, f32)| {
        engine.set_tool(ToolType::Pen);
        let mut style = WritingEngine::default_style_for_tool(&ToolType::Pen);
        style.color = color.to_string();
        engine.set_style(style);
        engine.handle_pointer_event(event(Down, from.0, from.1, 1));
        engine.handle_pointer_event(event(Move, (from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0, 2));
        let packet = engine.handle_pointer_event(event(Up, to.0, to.1, 3));
        packet.render_items[0].stroke_id.clone()
    };
    pen(&mut engine, "#0000ff", (100.0, 100.0), (400.0, 100.0));
    let red = pen(&mut engine, "#ff0000", (350.0, 60.0), (350.0, 220.0));
    // Over the red one only: it has to move with it.
    let on_red = pen(&mut engine, "#000000", (320.0, 200.0), (380.0, 200.0));
    for row in 0..100 {
        let y = 400.0 + row as f32 * 10.0;
        pen(&mut engine, "#000000", (100.0, y), (400.0, y));
    }

    // What a host does with a packet: drop, then add or update in place.
    let mut shown = ids(&engine);
    let mut apply = |packet: &writing_engine::RenderPacket| {
        assert!(!packet.full_redraw);
        for id in packet.deleted_stroke_ids.iter().chain(&packet.discarded_stroke_ids) {
            shown.retain(|shown| shown != id);
        }
        for item in &packet.render_items {
            if !shown.contains(&item.stroke_id) {
                shown.push(item.stroke_id.clone());
            }
        }
    };
    engine.set_tool(ToolType::Eraser);
    let mut up = None;
    for (kind, y) in [(Down, 80.0), (Move, 120.0), (Up, 120.0)] {
        let mut e = event(kind, 200.0, y, 100);
        e.eraser_mode = writing_engine::EraserMode::Partial;
        let packet = engine.handle_pointer_event(e);
        apply(&packet);
        up = Some(packet);
    }
    let up = up.unwrap();
    assert_eq!(up.discarded_stroke_ids, [red.clone(), on_red.clone()]);
    assert_eq!(up.render_items.len(), 2, "not the whole page");

    let page = ids(&engine);
    let place = |id: &String| shown.iter().position(|shown| shown == id).unwrap();
    let right_piece = &page[1];
    assert!(place(right_piece) < place(&red));
    assert!(place(&red) < place(&on_red));
}
