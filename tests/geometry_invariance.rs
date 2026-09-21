//! Geometry-invariance harness, engine half (Workstream A).
//!
//! Fixed synthetic pointer sequences go through `WritingEngine` exactly as a
//! host sends them, and the committed `RenderItem`s at pen-up are compared
//! byte for byte against `tests/fixtures/geometry_invariance/committed.json`.
//! The frontend half (`frontend/tests/geometry-invariance.selfcheck.cjs`)
//! replays that same file through the canvas painter.
//!
//! A diff here means committed ink changed. If that is intended, rerun with
//! `INKDESK_UPDATE_SNAPSHOTS=1` and review the fixture diff.
//!
//! Three guards ride along with the base cases:
//! - D (tilt): every event carries fixed nonzero tilt. `tilt_enabled` defaults
//!   to false, so it must be a no-op — see the proof required alongside
//!   `INKDESK_UPDATE_SNAPSHOTS=1` in `committed_geometry_matches_snapshot`'s
//!   doc comment below.
//! - B (scribble-to-erase): the `*__over_ink` cases draw each ink tool's
//!   sequence over a pre-existing base stroke and snapshot the deletion lists
//!   alongside the geometry, so a future scribble-to-erase landing cannot
//!   change what gets deleted without a reviewed snapshot diff.
//! - C (stroke-end pause / snap-to-shape): `end_pause` and `mid_pause` hold
//!   the pointer still for ~300 ms at the end and in the middle of a stroke.
//!   `pen__end_hold` holds for ~450 ms at the end, so it snaps to a line.

use std::path::PathBuf;

use writing_engine::{InputEvent, InputEventType, PointerType, RenderPacket, StrokeStyle, ToolType, WritingEngine};

const TOOLS: [(&str, ToolType); 6] = [
    ("pen", ToolType::Pen),
    ("ballpoint", ToolType::Ballpoint),
    ("fountain_pen", ToolType::FountainPen),
    ("pencil", ToolType::Pencil),
    ("highlighter", ToolType::Highlighter),
    ("shape", ToolType::Shape),
];

/// Ink tools only (excludes `shape`) — used for the `*__over_ink` cases.
const INK_TOOLS: [(&str, ToolType); 5] = [
    ("pen", ToolType::Pen),
    ("ballpoint", ToolType::Ballpoint),
    ("fountain_pen", ToolType::FountainPen),
    ("pencil", ToolType::Pencil),
    ("highlighter", ToolType::Highlighter),
];

const SEQUENCES: [&str; 6] = ["curve", "fast_hook", "slow_tremor", "straight", "end_pause", "mid_pause"];

/// (x, y, pressure, timestamp_ms). Deterministic: no RNG, 4 ms spacing.
fn sequence(name: &str) -> Vec<(f32, f32, f32, u64)> {
    match name {
        "end_pause" => return end_pause_sequence(),
        "mid_pause" => return mid_pause_sequence(),
        _ => {}
    }
    let n = 40usize;
    (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let pressure = 0.3 + 0.5 * (t * std::f32::consts::PI).sin();
            let (x, y) = match name {
                "straight" => (100.0 + 300.0 * t, 200.0),
                "curve" => {
                    let a = t * std::f32::consts::FRAC_PI_2;
                    (100.0 + 200.0 * a.sin(), 400.0 - 200.0 * a.cos())
                }
                // Fast along x, then a sharp hook back up-left over the last 20%.
                "fast_hook" => {
                    if t < 0.8 {
                        (100.0 + 500.0 * t, 300.0)
                    } else {
                        let u = (t - 0.8) / 0.2;
                        (500.0 - 60.0 * u, 300.0 - 80.0 * u)
                    }
                }
                // Slow line with a ±0.6 px wobble.
                "slow_tremor" => (100.0 + 60.0 * t, 250.0 + 0.6 * (i as f32 * 1.7).sin()),
                other => panic!("unknown sequence {other}"),
            };
            (x, y, pressure, i as u64 * 4)
        })
        .collect()
}

/// A straight stroke that goes still for its last ~300 ms (75 samples at 4 ms
/// spacing, same x/y within 0.5 px): the C-guard input for "hold still at
/// stroke end" (snap-to-shape).
fn end_pause_sequence() -> Vec<(f32, f32, f32, u64)> {
    end_still_sequence(75) // 75 * 4ms = 300ms
}

/// `end_pause_sequence` with a ~450 ms hold: past the 400 ms hold-to-snap
/// delay, so the pen stroke commits as a snapped line shape.
fn end_hold_sequence() -> Vec<(f32, f32, f32, u64)> {
    end_still_sequence(113) // 113 * 4ms = 452ms
}

fn end_still_sequence(pause_n: usize) -> Vec<(f32, f32, f32, u64)> {
    let move_n = 20usize;
    let mut points = Vec::with_capacity(move_n + pause_n);
    for i in 0..move_n {
        let t = i as f32 / (move_n - 1) as f32;
        let pressure = 0.3 + 0.5 * (t * std::f32::consts::PI).sin();
        points.push((100.0 + 300.0 * t, 200.0, pressure, i as u64 * 4));
    }
    let (x, y, pressure, last_ts) = *points.last().unwrap();
    for j in 1..=pause_n {
        points.push((x, y, pressure, last_ts + j as u64 * 4));
    }
    points
}

/// A straight stroke with a ~300 ms still section in the middle (same
/// constraints as `end_pause_sequence`), then it keeps moving: the C-guard
/// input for "hold still mid-stroke", which must NOT snap.
fn mid_pause_sequence() -> Vec<(f32, f32, f32, u64)> {
    let move_n = 10usize;
    let pause_n = 75usize; // 75 * 4ms = 300ms
    let resume_n = 10usize;
    let mut points = Vec::with_capacity(move_n + pause_n + resume_n - 1);
    for i in 0..move_n {
        let t = (i as f32 / (move_n - 1) as f32) * 0.5;
        let pressure = 0.3 + 0.5 * (t * std::f32::consts::PI).sin();
        points.push((100.0 + 300.0 * t, 200.0, pressure, i as u64 * 4));
    }
    let (x, y, pressure, mid_ts) = *points.last().unwrap();
    for j in 1..=pause_n {
        points.push((x, y, pressure, mid_ts + j as u64 * 4));
    }
    let resume_ts = points.last().unwrap().3;
    for i in 1..resume_n {
        let t = 0.5 + (i as f32 / (resume_n - 1) as f32) * 0.5;
        let pressure = 0.3 + 0.5 * (t * std::f32::consts::PI).sin();
        points.push((100.0 + 300.0 * t, 200.0, pressure, resume_ts + i as u64 * 4));
    }
    points
}

/// The pre-existing base stroke for the `*__over_ink` cases: a straight
/// horizontal line across the middle of the other sequences' path, committed
/// before the test sequence is drawn over it.
fn base_stroke_points() -> Vec<(f32, f32, f32, u64)> {
    let n = 40usize;
    (0..n).map(|i| (80.0 + 540.0 * i as f32 / (n - 1) as f32, 250.0, 0.5, i as u64 * 4)).collect()
}

// D guard: every event carries fixed nonzero tilt, so a tilt-affects-width
// change shows up here. `pencil`/`fountain_pen` set `tilt_enabled: true` in
// their own tool defaults (pencil_tool.rs / fountain_pen_tool.rs) — not from
// any host/user setting — so their snapshots already include tilt-driven
// width; that is pre-existing engine behaviour this harness pins, and it is
// an input to Workstream D's audit, not something to fix or mask here.
fn pen_event(kind: InputEventType, (x, y, pressure, ts): (f32, f32, f32, u64)) -> InputEvent {
    let mut event = InputEvent::new(kind, "document_001", "page_001", 1, PointerType::Pen, x, y, ts);
    event.pressure = Some(pressure);
    event.tilt_x = Some(25.0);
    event.tilt_y = Some(8.0);
    event
}

/// Drive a full down/move.../up sequence and return the pen-up packet.
fn draw_stroke(engine: &mut WritingEngine, points: &[(f32, f32, f32, u64)]) -> RenderPacket {
    engine.handle_pointer_event(pen_event(InputEventType::PointerDown, points[0]));
    for point in &points[1..points.len() - 1] {
        engine.handle_pointer_event(pen_event(InputEventType::PointerMove, *point));
    }
    engine.handle_pointer_event(pen_event(InputEventType::PointerUp, *points.last().unwrap()))
}

/// The pen-up packet's committed (non-preview) items, renamed from the
/// process-global stroke id counter to `case` (the stable identity — see the
/// comment inline below).
fn committed_items(tool: ToolType, points: &[(f32, f32, f32, u64)], case: &str, style: Option<StrokeStyle>) -> serde_json::Value {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    engine.set_tool(tool);
    if let Some(style) = style {
        engine.set_style(style);
    }
    let packet = draw_stroke(&mut engine, points);
    let items: Vec<serde_json::Value> = packet
        .render_items
        .into_iter()
        .filter(|item| !item.is_preview)
        .map(|mut item| {
            // ponytail: stroke ids come from a process-global counter, so they
            // depend on test order; the case name is the stable identity.
            if item.grain_seed.as_deref() == Some(item.stroke_id.as_str()) {
                item.grain_seed = Some(case.to_string());
            }
            item.stroke_id = case.to_string();
            serde_json::to_value(item).expect("RenderItem serializes")
        })
        .collect();
    assert!(!items.is_empty(), "{case}: pen-up committed nothing");
    serde_json::Value::Array(items)
}

/// B guard: commit a base stroke, draw `tool`'s stroke (given as raw points)
/// over it, and return the test stroke's committed items plus its pen-up
/// packet's (sorted, id-normalized) deletion lists. Only the second (test)
/// stroke's commit is snapshotted.
///
/// A scribble-to-erase pen-up commits nothing (its `render_items` is empty,
/// since the packet is a deletion, not a commit), so `test_id` falls back to
/// the packet's own `discarded_stroke_ids` — the scribble's id — to keep the
/// deletion/discard lists normalized to stable case names instead of raw
/// (test-order-dependent) generated ids. Callers decide whether an empty
/// `items` is acceptable for their case; this function does not assert on it.
fn committed_items_over_ink(tool: ToolType, points: &[(f32, f32, f32, u64)], case: &str) -> (serde_json::Value, Vec<String>, Vec<String>) {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    let base_packet = draw_stroke(&mut engine, &base_stroke_points());
    let base_id = base_packet.render_items.iter().find(|item| !item.is_preview).map(|item| item.stroke_id.clone());

    engine.set_tool(tool);
    let packet = draw_stroke(&mut engine, points);
    let test_id = packet
        .render_items
        .iter()
        .find(|item| !item.is_preview)
        .map(|item| item.stroke_id.clone())
        .or_else(|| packet.discarded_stroke_ids.first().cloned());

    let base_name = format!("{case}__base");
    let normalize = |id: &String| -> String {
        if Some(id) == test_id.as_ref() {
            case.to_string()
        } else if Some(id) == base_id.as_ref() {
            base_name.clone()
        } else {
            id.clone()
        }
    };
    let mut deleted: Vec<String> = packet.deleted_stroke_ids.iter().map(&normalize).collect();
    deleted.sort();
    let mut discarded: Vec<String> = packet.discarded_stroke_ids.iter().map(&normalize).collect();
    discarded.sort();

    let items: Vec<serde_json::Value> = packet
        .render_items
        .into_iter()
        .filter(|item| !item.is_preview)
        .map(|mut item| {
            if item.grain_seed.as_deref() == Some(item.stroke_id.as_str()) {
                item.grain_seed = Some(case.to_string());
            }
            item.stroke_id = case.to_string();
            serde_json::to_value(item).expect("RenderItem serializes")
        })
        .collect();
    (serde_json::Value::Array(items), deleted, discarded)
}

/// B guard: a zig-zag that sweeps across the base stroke's full width on
/// every leg while inching down in y just enough to reach the (thin) base
/// line — the oscillation (x) range must stay far bigger than the drift (y)
/// range, or the covariance's principal axis follows the drift instead of
/// the oscillation and the reversal count collapses to ~0 (see
/// `eraser/scribble.rs`'s own unit tests for the same threshold math).
fn scribble_sequence() -> Vec<(f32, f32, f32, u64)> {
    let base = base_stroke_points();
    let min_x = base.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let max_x = base.iter().map(|p| p.0).fold(f32::MIN, f32::max);
    let base_y = base[0].1;

    let legs = 10usize;
    let mut vertices = vec![(min_x - 10.0, base_y - 5.0)];
    let mut y = base_y - 5.0;
    for i in 0..legs {
        let x = if i % 2 == 0 { max_x + 10.0 } else { min_x - 10.0 };
        y += 1.0;
        vertices.push((x, y));
    }

    let mut points = Vec::new();
    let mut ts = 0u64;
    for pair in vertices.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        let dist = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        let steps = (dist / 4.0).round().max(1.0) as usize;
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            points.push((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, 0.5, ts));
            ts += 4;
        }
    }
    let last = *vertices.last().unwrap();
    points.push((last.0, last.1, 0.5, ts));
    points
}

/// B guard: 8 separate straight diagonal strokes over the base stroke's
/// width. Each is a straight line (0 principal-axis reversals), so none of
/// them is ever a scribble — crosshatch shading must commit every stroke.
fn crosshatch_sequences() -> Vec<Vec<(f32, f32, f32, u64)>> {
    let base = base_stroke_points();
    let min_x = base.iter().map(|p| p.0).fold(f32::MAX, f32::min);
    let max_x = base.iter().map(|p| p.0).fold(f32::MIN, f32::max);
    let leg_width = (max_x - min_x) / 8.0;
    let base_y = base[0].1;

    (0..8)
        .map(|i| {
            let x0 = min_x + i as f32 * leg_width;
            let x1 = x0 + leg_width;
            let steps = 20usize;
            (0..=steps)
                .map(|s| {
                    let t = s as f32 / steps as f32;
                    (x0 + (x1 - x0) * t, base_y - 50.0 + 100.0 * t, 0.5, s as u64 * 4)
                })
                .collect()
        })
        .collect()
}

/// B guard: like `committed_items_over_ink`, but for 8 separate crosshatch
/// strokes drawn over the base — the concatenated committed items of all 8,
/// and the union of their (expected-empty) deletion/discard lists.
fn committed_items_crosshatch_over_ink(case: &str) -> (serde_json::Value, Vec<String>, Vec<String>) {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    let base_packet = draw_stroke(&mut engine, &base_stroke_points());
    let base_id = base_packet.render_items.iter().find(|item| !item.is_preview).map(|item| item.stroke_id.clone());

    let mut all_items = Vec::new();
    let mut deleted: Vec<String> = Vec::new();
    let mut discarded: Vec<String> = Vec::new();
    for (index, seq) in crosshatch_sequences().into_iter().enumerate() {
        let packet = draw_stroke(&mut engine, &seq);
        let stroke_name = format!("{case}__{index}");
        let test_id = packet.render_items.iter().find(|item| !item.is_preview).map(|item| item.stroke_id.clone());

        let normalize = |id: &String| -> String {
            if Some(id) == test_id.as_ref() {
                stroke_name.clone()
            } else if Some(id) == base_id.as_ref() {
                format!("{case}__base")
            } else {
                id.clone()
            }
        };
        deleted.extend(packet.deleted_stroke_ids.iter().map(&normalize));
        discarded.extend(packet.discarded_stroke_ids.iter().map(&normalize));

        for mut item in packet.render_items.into_iter().filter(|item| !item.is_preview) {
            if item.grain_seed.as_deref() == Some(item.stroke_id.as_str()) {
                item.grain_seed = Some(stroke_name.clone());
            }
            item.stroke_id = stroke_name.clone();
            all_items.push(serde_json::to_value(item).expect("RenderItem serializes"));
        }
    }
    deleted.sort();
    discarded.sort();
    assert!(!all_items.is_empty(), "{case}: crosshatch committed nothing");
    (serde_json::Value::Array(all_items), deleted, discarded)
}

fn snapshot() -> String {
    let mut cases = Vec::new();
    for (tool_name, tool) in TOOLS {
        for seq in SEQUENCES {
            let case = format!("{tool_name}__{seq}");
            let items = committed_items(tool.clone(), &sequence(seq), &case, None);
            cases.push(serde_json::json!({ "case": case, "items": items }));
        }
    }
    for (tool_name, tool) in INK_TOOLS {
        for seq in SEQUENCES {
            let case = format!("{tool_name}__{seq}__over_ink");
            let (items, deleted_stroke_ids, discarded_stroke_ids) = committed_items_over_ink(tool.clone(), &sequence(seq), &case);
            assert!(!items.as_array().unwrap().is_empty(), "{case}: pen-up committed nothing");
            cases.push(serde_json::json!({
                "case": case,
                "items": items,
                "deleted_stroke_ids": deleted_stroke_ids,
                "discarded_stroke_ids": discarded_stroke_ids,
            }));
        }
    }
    {
        let case = "pen__scribble__over_ink".to_string();
        let (items, deleted_stroke_ids, discarded_stroke_ids) =
            committed_items_over_ink(ToolType::Pen, &scribble_sequence(), &case);
        cases.push(serde_json::json!({
            "case": case,
            "items": items,
            "deleted_stroke_ids": deleted_stroke_ids,
            "discarded_stroke_ids": discarded_stroke_ids,
        }));
    }
    {
        let case = "pen__end_hold".to_string();
        let items = committed_items(ToolType::Pen, &end_hold_sequence(), &case, None);
        assert_eq!(items[0]["tool_type"], "shape", "{case}: must snap");
        cases.push(serde_json::json!({ "case": case, "items": items }));
    }
    {
        let case = "pen__crosshatch__over_ink".to_string();
        let (items, deleted_stroke_ids, discarded_stroke_ids) = committed_items_crosshatch_over_ink(&case);
        cases.push(serde_json::json!({
            "case": case,
            "items": items,
            "deleted_stroke_ids": deleted_stroke_ids,
            "discarded_stroke_ids": discarded_stroke_ids,
        }));
    }
    cases.sort_by(|a, b| a["case"].as_str().cmp(&b["case"].as_str()));
    serde_json::to_string_pretty(&cases).unwrap() + "\n"
}

#[test]
fn committed_geometry_matches_snapshot() {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures", "geometry_invariance", "committed.json"]
        .iter()
        .collect();
    let actual = snapshot();
    if std::env::var("INKDESK_UPDATE_SNAPSHOTS").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
        panic!("snapshot rewritten at {} — review the diff, then rerun without INKDESK_UPDATE_SNAPSHOTS", path.display());
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing snapshot {} ({e}); run with INKDESK_UPDATE_SNAPSHOTS=1", path.display()));
    assert!(actual == expected, "committed geometry changed vs {}", path.display());
}

/// D: pencil and fountain with `tilt_enabled = tilt_dynamics = true`, over the
/// same six sequences and fixed 25°/8° tilt. A separate fixture, so the default
/// (dynamics off) `committed.json` stays byte-identical.
fn tilt_dynamics_snapshot() -> String {
    use writing_engine::tool::{fountain_pen_tool, pencil_tool};
    let mut cases = Vec::new();
    for (tool_name, tool, mut style) in [
        ("fountain_pen", ToolType::FountainPen, fountain_pen_tool::default_style()),
        ("pencil", ToolType::Pencil, pencil_tool::default_style()),
    ] {
        style.tilt_enabled = true;
        style.tilt_dynamics = true;
        for seq in SEQUENCES {
            let case = format!("{tool_name}__{seq}__tilt_dynamics");
            let items = committed_items(tool.clone(), &sequence(seq), &case, Some(style.clone()));
            cases.push(serde_json::json!({ "case": case, "items": items }));
        }
    }
    serde_json::to_string_pretty(&cases).unwrap() + "\n"
}

#[test]
fn tilt_dynamics_geometry_matches_snapshot() {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures", "geometry_invariance", "tilt_dynamics.json"]
        .iter()
        .collect();
    let actual = tilt_dynamics_snapshot();
    if std::env::var("INKDESK_UPDATE_SNAPSHOTS").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &actual).unwrap();
        panic!("snapshot rewritten at {} — review the diff, then rerun without INKDESK_UPDATE_SNAPSHOTS", path.display());
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing snapshot {} ({e}); run with INKDESK_UPDATE_SNAPSHOTS=1", path.display()));
    assert!(actual == expected, "tilt-dynamics geometry changed vs {}", path.display());
}

#[test]
fn snapshot_is_deterministic() {
    assert_eq!(snapshot(), snapshot());
}
