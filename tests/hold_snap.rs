//! Engine-level hold-at-stroke-end snap-to-shape tests (Workstream C, Task 1).
//! Same `pen_event`/`draw_stroke` pattern as `tests/geometry_invariance.rs`,
//! but every packet is kept so mid-hold previews can be asserted on.

use writing_engine::{
    InputEvent, InputEventType, PointerType, RenderPacket, StrokeStyle, ToolType, WritingEngine,
};

/// (x, y, ts, suppress_preview)
type Sample = (f32, f32, u64, bool);

fn pen_event(kind: InputEventType, (x, y, ts, suppress): Sample) -> InputEvent {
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
    event.suppress_preview = suppress;
    event
}

/// Every packet of a down/move.../up sequence, in order (last = pen-up).
fn draw_stroke(engine: &mut WritingEngine, points: &[Sample]) -> Vec<RenderPacket> {
    let mut packets =
        vec![engine.handle_pointer_event(pen_event(InputEventType::PointerDown, points[0]))];
    for point in &points[1..points.len() - 1] {
        packets.push(engine.handle_pointer_event(pen_event(InputEventType::PointerMove, *point)));
    }
    packets.push(engine.handle_pointer_event(pen_event(
        InputEventType::PointerUp,
        *points.last().unwrap(),
    )));
    packets
}

fn engine_with(tool: ToolType) -> WritingEngine {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    engine.set_tool(tool);
    engine
}

/// A 200-unit straight line at 4 ms per sample, ending at t = 196 ms.
fn line() -> Vec<Sample> {
    (0..50)
        .map(|i| (100.0 + i as f32 * 4.0, 200.0, i as u64 * 4, false))
        .collect()
}

/// Append a still hold of `ms` after the last sample: 4 ms moves with
/// sub-unit jitter.
fn hold(mut points: Vec<Sample>, ms: u64) -> Vec<Sample> {
    let (x, y, ts, _) = *points.last().unwrap();
    for j in 1..=ms / 4 {
        let jitter = if j % 2 == 0 { 0.4 } else { -0.4 };
        points.push((x + jitter, y - jitter, ts + j * 4, false));
    }
    points
}

fn circle() -> Vec<Sample> {
    (0..=60)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / 60.0;
            (
                300.0 + 80.0 * a.cos(),
                300.0 + 80.0 * a.sin(),
                i as u64 * 4,
                false,
            )
        })
        .collect()
}

fn committed(packet: &RenderPacket) -> &writing_engine::render::render_item::RenderItem {
    packet
        .render_items
        .iter()
        .find(|item| !item.is_preview)
        .expect("pen-up commits an item")
}

fn shape_previews(
    packets: &[RenderPacket],
) -> Vec<(usize, &writing_engine::render::render_item::RenderItem)> {
    packets
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.render_items.iter().map(move |item| (i, item)))
        .filter(|(_, item)| item.is_preview && item.tool_type == ToolType::Shape)
        .collect()
}

#[test]
fn a_line_then_a_450ms_hold_previews_and_commits_a_line_shape() {
    let mut engine = engine_with(ToolType::Pen);
    engine.set_style(StrokeStyle::pen("#123456", 3.0));
    let packets = draw_stroke(&mut engine, &hold(line(), 450));

    let previews = shape_previews(&packets[..packets.len() - 1]);
    assert_eq!(previews.len(), 1, "exactly one snap preview is sent");
    let (_, preview) = previews[0];
    assert_eq!(preview.render_points.len(), 2);
    assert!(
        preview.points_start.is_none(),
        "snap preview is a full item"
    );

    let item = committed(packets.last().unwrap());
    assert_eq!(item.tool_type, ToolType::Shape);
    assert_eq!(item.color, "#123456");
    assert_eq!(item.stroke_id, preview.stroke_id);
    assert_eq!(
        engine
            .document()
            .get_page("page_001")
            .unwrap()
            .strokes
            .len(),
        1
    );
}

#[test]
fn a_300ms_hold_commits_ink() {
    let mut engine = engine_with(ToolType::Pen);
    let packets = draw_stroke(&mut engine, &hold(line(), 300));
    assert!(shape_previews(&packets).is_empty());
    assert_eq!(committed(packets.last().unwrap()).tool_type, ToolType::Pen);
}

#[test]
fn moving_away_after_a_snap_restores_ink_and_commits_ink() {
    let mut engine = engine_with(ToolType::Pen);
    let mut points = hold(line(), 450);
    let (x, y, ts, _) = *points.last().unwrap();
    for k in 1..=5 {
        points.push((x + k as f32 * 2.0, y, ts + k * 4, false));
    }
    let packets = draw_stroke(&mut engine, &points);

    let (snap_index, _) = shape_previews(&packets)[0];
    let restored = packets[snap_index + 1..]
        .iter()
        .flat_map(|p| p.render_items.iter())
        .find(|item| item.is_preview)
        .expect("a preview follows the cancel");
    assert_eq!(restored.tool_type, ToolType::Pen);
    assert!(
        restored.points_start.is_none(),
        "cancel re-sends a full ink item"
    );
    assert_eq!(committed(packets.last().unwrap()).tool_type, ToolType::Pen);
}

#[test]
fn a_snap_on_a_suppressed_sample_is_resent_on_the_next_unsuppressed_one() {
    let mut engine = engine_with(ToolType::Pen);
    // Hold samples from t = 196 + 380 ms onward are suppressed up to +440 ms,
    // so the 400 ms snap lands on a gated sample.
    let points: Vec<Sample> = hold(line(), 480)
        .into_iter()
        .map(|(x, y, ts, _)| (x, y, ts, (576..=636).contains(&ts)))
        .collect();
    let packets = draw_stroke(&mut engine, &points);

    let previews = shape_previews(&packets);
    assert_eq!(previews.len(), 1);
    let (index, _) = previews[0];
    // packets[i] answers points[i].
    assert_eq!(points[index].2, 640, "resent on the first ungated sample");
    assert_eq!(
        committed(packets.last().unwrap()).tool_type,
        ToolType::Shape
    );
}

#[test]
fn a_hold_with_no_intermediate_events_snaps_at_lift() {
    let mut engine = engine_with(ToolType::Pen);
    let mut points = line();
    let (x, y, ts, _) = *points.last().unwrap();
    points.push((x, y, ts + 500, false));
    let packets = draw_stroke(&mut engine, &points);
    assert_eq!(
        committed(packets.last().unwrap()).tool_type,
        ToolType::Shape
    );
}

#[test]
fn a_circle_then_a_hold_commits_an_ellipse() {
    let mut engine = engine_with(ToolType::Pen);
    let packets = draw_stroke(&mut engine, &hold(circle(), 450));
    let item = committed(packets.last().unwrap());
    assert_eq!(item.tool_type, ToolType::Shape);
    let stroke = &engine.document().get_page("page_001").unwrap().strokes[0];
    assert_eq!(stroke.points.len(), 64, "ellipse outline");
}

#[test]
fn a_held_dot_commits_ink() {
    let mut engine = engine_with(ToolType::Pen);
    let points: Vec<Sample> = (0..113u64)
        .map(|j| {
            let jitter = if j % 2 == 0 { 0.6 } else { -0.6 };
            (300.0 + jitter, 300.0 - jitter, j * 4, false)
        })
        .collect();
    let packets = draw_stroke(&mut engine, &points);
    assert!(shape_previews(&packets).is_empty());
    assert_eq!(committed(packets.last().unwrap()).tool_type, ToolType::Pen);
}

#[test]
fn resting_at_pen_down_then_drawing_a_line_commits_ink() {
    let mut engine = engine_with(ToolType::Pen);
    let rest: Vec<Sample> = (0..113u64)
        .map(|j| {
            let jitter = if j % 2 == 0 { 0.4 } else { -0.4 };
            (100.0 + jitter, 200.0, j * 4, false)
        })
        .collect();
    let rest_end = rest.last().unwrap().2;
    let mut points = rest.clone();
    points.extend(
        line()
            .into_iter()
            .map(|(x, y, ts, s)| (x, y, rest_end + 4 + ts, s)),
    );
    let packets = draw_stroke(&mut engine, &points);
    assert!(shape_previews(&packets).is_empty());
    assert_eq!(committed(packets.last().unwrap()).tool_type, ToolType::Pen);
}

/// Hold 450 ms, then move away 2 units per sample; `suppressed` marks which
/// of the move-away samples (by 0-based index) are suppressed.
fn hold_then_move_away(suppressed: &[usize]) -> (Vec<Sample>, usize) {
    let mut points = hold(line(), 450);
    let first_away = points.len();
    let (x, y, ts, _) = *points.last().unwrap();
    for k in 0..8u64 {
        points.push((
            x + (k + 1) as f32 * 2.0,
            y,
            ts + (k + 1) * 4,
            suppressed.contains(&(k as usize)),
        ));
    }
    (points, first_away)
}

fn first_preview(
    packet: &RenderPacket,
) -> Option<&writing_engine::render::render_item::RenderItem> {
    packet.render_items.iter().find(|item| item.is_preview)
}

#[test]
fn the_delta_after_a_cancel_continues_without_a_gap() {
    let mut engine = engine_with(ToolType::Pen);
    let (points, first_away) = hold_then_move_away(&[]);
    let packets = draw_stroke(&mut engine, &points);

    let cancel = first_preview(&packets[first_away]).expect("cancel re-sends ink");
    assert_eq!(cancel.tool_type, ToolType::Pen);
    assert!(cancel.points_start.is_none());
    let full_len = cancel.render_points.len();

    let delta = first_preview(&packets[first_away + 1]).expect("next move sends a delta");
    let start = delta.points_start.expect("a delta, not a full item");
    assert!(
        start <= full_len,
        "gap: delta starts at {start}, full preview had {full_len}"
    );
    assert!(
        start + delta.render_points.len() > full_len,
        "delta adds the new point"
    );
}

#[test]
fn a_cancel_on_a_suppressed_sample_is_resent_on_the_next_ungated_one() {
    let mut engine = engine_with(ToolType::Pen);
    let (points, first_away) = hold_then_move_away(&[0, 1]);
    let packets = draw_stroke(&mut engine, &points);

    assert!(first_preview(&packets[first_away]).is_none());
    assert!(first_preview(&packets[first_away + 1]).is_none());
    let resent = first_preview(&packets[first_away + 2]).expect("cancel re-sent");
    assert_eq!(resent.tool_type, ToolType::Pen);
    assert!(resent.points_start.is_none(), "a full ink item");
    assert_eq!(committed(packets.last().unwrap()).tool_type, ToolType::Pen);
}

#[test]
fn the_highlighter_never_snaps() {
    let mut engine = engine_with(ToolType::Highlighter);
    let packets = draw_stroke(&mut engine, &hold(line(), 450));
    assert!(shape_previews(&packets).is_empty());
    assert_eq!(
        committed(packets.last().unwrap()).tool_type,
        ToolType::Highlighter
    );
}

#[test]
fn hold_snap_ms_zero_never_snaps() {
    let mut engine = engine_with(ToolType::Pen);
    engine.set_hold_snap_ms(0);
    let packets = draw_stroke(&mut engine, &hold(line(), 450));
    assert!(shape_previews(&packets).is_empty());
    assert_eq!(committed(packets.last().unwrap()).tool_type, ToolType::Pen);
}

#[test]
fn disabling_hold_snap_while_a_snap_is_shown_resends_full_ink() {
    let mut engine = engine_with(ToolType::Pen);
    let points = hold(line(), 450);
    engine.handle_pointer_event(pen_event(InputEventType::PointerDown, points[0]));
    let mut shown = false;
    for point in &points[1..] {
        let packet = engine.handle_pointer_event(pen_event(InputEventType::PointerMove, *point));
        shown |= !shape_previews(std::slice::from_ref(&packet)).is_empty();
    }
    assert!(shown, "the snapped shape is shown");

    engine.set_hold_snap_ms(0);
    let (x, y, ts, _) = *points.last().unwrap();
    let packet = engine.handle_pointer_event(pen_event(
        InputEventType::PointerMove,
        (x + 0.2, y, ts + 4, false),
    ));
    let preview = first_preview(&packet).expect("ink is re-sent");
    assert_eq!(preview.tool_type, ToolType::Pen);
    assert!(preview.points_start.is_none(), "a full ink item, not a stale delta");

    let up = engine.handle_pointer_event(pen_event(
        InputEventType::PointerUp,
        (x + 0.4, y, ts + 8, false),
    ));
    assert_eq!(committed(&up).tool_type, ToolType::Pen);
}

fn triangle() -> Vec<Sample> {
    // Three edges of ~20 samples each, started mid-edge, closed 4 units short.
    let corners = [(200.0f32, 200.0f32), (400.0, 220.0), (260.0, 380.0)];
    let mut samples = Vec::new();
    for edge in 0..3 {
        let (a, b) = (corners[edge], corners[(edge + 1) % 3]);
        for step in 0..20 {
            let t = step as f32 / 20.0;
            let wobble = if (edge * 20 + step) % 2 == 0 { 0.8 } else { -0.8 };
            samples.push((a.0 + (b.0 - a.0) * t + wobble, a.1 + (b.1 - a.1) * t - wobble));
        }
    }
    samples.rotate_left(9);
    let first = samples[0];
    samples.push((first.0 + 3.0, first.1 - 2.0));
    samples
        .into_iter()
        .enumerate()
        .map(|(i, (x, y))| (x, y, i as u64 * 4, false))
        .collect()
}

#[test]
fn a_triangle_then_a_hold_commits_a_three_corner_shape() {
    let mut engine = engine_with(ToolType::Pen);
    let packets = draw_stroke(&mut engine, &hold(triangle(), 450));
    let item = committed(packets.last().unwrap());
    assert_eq!(item.tool_type, ToolType::Shape);
    let stroke = &engine.document().get_page("page_001").unwrap().strokes[0];
    assert_eq!(stroke.points.len(), 4, "three corners plus the closing point");
    assert_eq!((stroke.points[0].x, stroke.points[0].y), (stroke.points[3].x, stroke.points[3].y));
}
