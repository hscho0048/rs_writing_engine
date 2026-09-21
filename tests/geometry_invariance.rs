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

use std::path::PathBuf;

use writing_engine::{InputEvent, InputEventType, PointerType, RenderPacket, ToolType, WritingEngine};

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
    let move_n = 20usize;
    let pause_n = 75usize; // 75 * 4ms = 300ms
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
fn committed_items(tool: ToolType, points: &[(f32, f32, f32, u64)], case: &str) -> serde_json::Value {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    engine.set_tool(tool);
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

/// B guard: commit a base stroke, draw `tool`'s `seq` over it, and return the
/// test stroke's committed items plus its pen-up packet's (sorted, id-normalized)
/// deletion lists. Only the second (test) stroke's commit is snapshotted.
fn committed_items_over_ink(tool: ToolType, seq: &str, case: &str) -> (serde_json::Value, Vec<String>, Vec<String>) {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    let base_packet = draw_stroke(&mut engine, &base_stroke_points());
    let base_id = base_packet.render_items.iter().find(|item| !item.is_preview).map(|item| item.stroke_id.clone());

    engine.set_tool(tool);
    let packet = draw_stroke(&mut engine, &sequence(seq));
    let test_id = packet.render_items.iter().find(|item| !item.is_preview).map(|item| item.stroke_id.clone());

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
    assert!(!items.is_empty(), "{case}: pen-up committed nothing");
    (serde_json::Value::Array(items), deleted, discarded)
}

fn snapshot() -> String {
    let mut cases = Vec::new();
    for (tool_name, tool) in TOOLS {
        for seq in SEQUENCES {
            let case = format!("{tool_name}__{seq}");
            let items = committed_items(tool.clone(), &sequence(seq), &case);
            cases.push(serde_json::json!({ "case": case, "items": items }));
        }
    }
    for (tool_name, tool) in INK_TOOLS {
        for seq in SEQUENCES {
            let case = format!("{tool_name}__{seq}__over_ink");
            let (items, deleted_stroke_ids, discarded_stroke_ids) = committed_items_over_ink(tool.clone(), seq, &case);
            cases.push(serde_json::json!({
                "case": case,
                "items": items,
                "deleted_stroke_ids": deleted_stroke_ids,
                "discarded_stroke_ids": discarded_stroke_ids,
            }));
        }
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

#[test]
fn snapshot_is_deterministic() {
    assert_eq!(snapshot(), snapshot());
}
