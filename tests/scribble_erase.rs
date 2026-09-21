//! Engine-level scribble-to-erase tests (Workstream B, Task 1). Drives
//! `WritingEngine` through real pointer sequences exactly like
//! `tests/geometry_invariance.rs`'s `pen_event`/`draw_stroke` pattern, then
//! asserts on the pen-up `RenderPacket` and the document.

use writing_engine::stroke::stroke::Stroke;
use writing_engine::stroke::stroke_point::StrokePoint;
use writing_engine::{
    InputEvent, InputEventType, PointerType, RenderPacket, StrokeStyle, ToolType, WritingEngine,
};

fn pen_event(kind: InputEventType, (x, y, ts): (f32, f32, u64)) -> InputEvent {
    let mut event = InputEvent::new(
        kind,
        "document_001",
        "page_001",
        1,
        PointerType::Pen,
        x,
        y,
        ts,
    );
    event.pressure = Some(0.5);
    event
}

fn draw_stroke(engine: &mut WritingEngine, points: &[(f32, f32, u64)]) -> RenderPacket {
    engine.handle_pointer_event(pen_event(InputEventType::PointerDown, points[0]));
    for point in &points[1..points.len() - 1] {
        engine.handle_pointer_event(pen_event(InputEventType::PointerMove, *point));
    }
    engine.handle_pointer_event(pen_event(
        InputEventType::PointerUp,
        *points.last().unwrap(),
    ))
}

/// Sample a polyline (given as vertices) into ~`spacing`-unit steps, 4 ms apart.
fn densify(vertices: &[(f32, f32)], spacing: f32) -> Vec<(f32, f32, u64)> {
    let mut points = Vec::new();
    let mut ts = 0u64;
    for pair in vertices.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        let dist = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        let steps = (dist / spacing).round().max(1.0) as usize;
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            points.push((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, ts));
            ts += 4;
        }
    }
    let last = *vertices.last().unwrap();
    points.push((last.0, last.1, ts));
    points
}

/// A zig-zag that oscillates in x between `start.0` and `start.0 + amplitude`
/// while drifting down in y — dense and reversal-heavy enough to pass
/// `is_scribble` comfortably (see `eraser::scribble`'s unit tests for the
/// threshold math this mirrors).
fn scribble_over(
    start: (f32, f32),
    amplitude: f32,
    legs: usize,
    drift_per_leg: f32,
) -> Vec<(f32, f32, u64)> {
    let mut vertices = vec![start];
    let mut y = start.1;
    for i in 0..legs {
        let x = if i % 2 == 0 {
            start.0 + amplitude
        } else {
            start.0
        };
        y += drift_per_leg;
        vertices.push((x, y));
    }
    densify(&vertices, 3.0)
}

/// Word bbox is roughly x:100-120, y:100-150. The scribble oscillates across
/// x:90-210 while drifting y:90-162, so its raw bbox fully contains the
/// word's (inflated) bbox. The oscillation amplitude (120) is kept well above
/// the total drift (72): with points densified along each leg, a covariance
/// axis follows whichever coordinate has the bigger *range*, not whichever
/// one visually "oscillates" — so drift must stay clearly smaller than
/// amplitude for the principal axis (and thus the reversal count) to track
/// the oscillation instead of the drift.
fn scribble_over_word() -> Vec<(f32, f32, u64)> {
    scribble_over((90.0, 90.0), 120.0, 12, 6.0)
}

fn word_stroke(id: &str, x: f32) -> Stroke {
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

/// A fresh engine with a two-stroke "word" already on the page, inserted
/// directly (bypassing `commit_stroke`) so the undo stack starts empty — the
/// only history entry the scribble test cares about is the scribble's own.
fn engine_with_word() -> (WritingEngine, Vec<String>) {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    let word_ids = vec!["word_1".to_string(), "word_2".to_string()];
    {
        let page = engine
            .document_mut()
            .ensure_page("page_001", 1080.0, 1920.0);
        page.add_stroke(word_stroke(&word_ids[0], 105.0));
        page.add_stroke(word_stroke(&word_ids[1], 118.0));
    }
    engine.set_tool(ToolType::Pen);
    (engine, word_ids)
}

#[test]
fn scribble_over_word_deletes_and_discards_in_one_undo_entry() {
    let (mut engine, mut word_ids) = engine_with_word();
    word_ids.sort();

    let packet = draw_stroke(&mut engine, &scribble_over_word());

    // One packet carries both the deletion and the scribble's own discard —
    // no non-preview render item (nothing commits).
    assert!(
        packet.render_items.iter().all(|item| item.is_preview),
        "scribble packet must not commit any ink: {:?}",
        packet.render_items
    );
    let mut deleted = packet.deleted_stroke_ids.clone();
    deleted.sort();
    assert_eq!(
        deleted, word_ids,
        "scribble must delete exactly the word strokes"
    );
    assert_eq!(
        packet.discarded_stroke_ids.len(),
        1,
        "the scribble itself must be discarded, not committed"
    );

    let page = engine.document().get_page("page_001").expect("page exists");
    assert!(
        word_ids
            .iter()
            .all(|id| !page.strokes.iter().any(|s| &s.stroke_id == id)),
        "word strokes must be gone from the page"
    );

    // One undo restores both word strokes in a single entry.
    engine.undo();
    let page = engine.document().get_page("page_001").expect("page exists");
    let mut restored: Vec<String> = page.strokes.iter().map(|s| s.stroke_id.clone()).collect();
    restored.sort();
    assert_eq!(
        restored, word_ids,
        "undo must restore both word strokes together"
    );

    // A second undo has nothing left to touch — the word stays intact.
    engine.undo();
    let page = engine.document().get_page("page_001").expect("page exists");
    let mut still_there: Vec<String> = page.strokes.iter().map(|s| s.stroke_id.clone()).collect();
    still_there.sort();
    assert_eq!(
        still_there, word_ids,
        "a second undo must not touch the restored word"
    );
}

#[test]
fn disabling_scribble_erase_commits_the_scribble() {
    let (mut engine, word_ids) = engine_with_word();
    engine.set_scribble_erase_enabled(false);

    let packet = draw_stroke(&mut engine, &scribble_over_word());

    assert!(
        packet.render_items.iter().any(|item| !item.is_preview),
        "with the setting off the scribble must commit as ink"
    );
    assert!(
        packet.deleted_stroke_ids.is_empty(),
        "nothing should be deleted when scribble erase is disabled"
    );

    let page = engine.document().get_page("page_001").expect("page exists");
    assert!(
        word_ids
            .iter()
            .all(|id| page.strokes.iter().any(|s| &s.stroke_id == id)),
        "word strokes must survive when scribble erase is disabled"
    );
}

#[test]
fn highlighter_commits_instead_of_erasing() {
    let (mut engine, word_ids) = engine_with_word();
    engine.set_tool(ToolType::Highlighter);

    let packet = draw_stroke(&mut engine, &scribble_over_word());

    assert!(
        packet.render_items.iter().any(|item| !item.is_preview),
        "the highlighter must commit even when drawn as a scribble"
    );
    assert!(
        packet.deleted_stroke_ids.is_empty(),
        "the highlighter must never erase by scribble"
    );

    let page = engine.document().get_page("page_001").expect("page exists");
    assert!(word_ids
        .iter()
        .all(|id| page.strokes.iter().any(|s| &s.stroke_id == id)));
}

#[test]
fn crosshatch_of_straight_strokes_produces_no_deletions() {
    let (mut engine, word_ids) = engine_with_word();

    // 8 separate straight diagonal strokes over the word. Each one alone has
    // zero principal-axis reversals, so none of them is ever a scribble.
    let mut total_deleted = 0usize;
    for i in 0..8 {
        let offset = i as f32 * 6.0;
        let vertices = vec![(90.0 + offset, 90.0), (140.0 + offset, 170.0)];
        let packet = draw_stroke(&mut engine, &densify(&vertices, 4.0));
        total_deleted += packet.deleted_stroke_ids.len();
        assert!(
            packet.render_items.iter().any(|item| !item.is_preview),
            "crosshatch stroke {i} must commit"
        );
    }

    assert_eq!(
        total_deleted, 0,
        "a crosshatch of straight strokes must never delete anything"
    );
    let page = engine.document().get_page("page_001").expect("page exists");
    assert!(word_ids
        .iter()
        .all(|id| page.strokes.iter().any(|s| &s.stroke_id == id)));
    assert_eq!(
        page.strokes.len(),
        word_ids.len() + 8,
        "the 8 crosshatch strokes must all be committed"
    );
}

#[test]
fn zigzag_shading_inside_an_outline_commits_and_the_outline_survives() {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);

    // A 200x200 outline rectangle, drawn as one stroke tracing its border.
    let outline_vertices = vec![
        (0.0, 0.0),
        (200.0, 0.0),
        (200.0, 200.0),
        (0.0, 200.0),
        (0.0, 0.0),
    ];
    let outline_packet = draw_stroke(&mut engine, &densify(&outline_vertices, 5.0));
    assert!(
        outline_packet
            .render_items
            .iter()
            .any(|item| !item.is_preview),
        "outline must commit"
    );
    let outline_id = outline_packet
        .render_items
        .iter()
        .find(|item| !item.is_preview)
        .map(|item| item.stroke_id.clone())
        .expect("outline committed an item");

    // Zig-zag shading well inside the outline's interior — passes is_scribble
    // on its own, but its bbox never comes close to containing the much
    // bigger outline bbox, so the outline is never a target.
    let shading = scribble_over((60.0, 60.0), 80.0, 12, 6.0);
    let shading_packet = draw_stroke(&mut engine, &shading);

    assert!(
        shading_packet
            .render_items
            .iter()
            .any(|item| !item.is_preview),
        "shading must commit as ink, not erase"
    );
    assert!(
        shading_packet.deleted_stroke_ids.is_empty(),
        "shading must not delete the outline"
    );

    let page = engine.document().get_page("page_001").expect("page exists");
    assert!(
        page.strokes.iter().any(|s| s.stroke_id == outline_id),
        "the outline must still be on the page"
    );
}
