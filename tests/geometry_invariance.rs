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

use std::path::PathBuf;

use writing_engine::{InputEvent, InputEventType, PointerType, ToolType, WritingEngine};

const TOOLS: [(&str, ToolType); 6] = [
    ("pen", ToolType::Pen),
    ("ballpoint", ToolType::Ballpoint),
    ("fountain_pen", ToolType::FountainPen),
    ("pencil", ToolType::Pencil),
    ("highlighter", ToolType::Highlighter),
    ("shape", ToolType::Shape),
];

/// (x, y, pressure, timestamp_ms). Deterministic: no RNG, 4 ms spacing.
fn sequence(name: &str) -> Vec<(f32, f32, f32, u64)> {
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

const SEQUENCES: [&str; 4] = ["curve", "fast_hook", "slow_tremor", "straight"];

fn pen_event(kind: InputEventType, (x, y, pressure, ts): (f32, f32, f32, u64)) -> InputEvent {
    let mut event = InputEvent::new(kind, "document_001", "page_001", 1, PointerType::Pen, x, y, ts);
    event.pressure = Some(pressure);
    event
}

fn committed_items(tool: ToolType, points: &[(f32, f32, f32, u64)], case: &str) -> serde_json::Value {
    let mut engine = WritingEngine::new("document_001", "Untitled", 1080.0, 1920.0);
    engine.set_tool(tool);
    engine.handle_pointer_event(pen_event(InputEventType::PointerDown, points[0]));
    for point in &points[1..points.len() - 1] {
        engine.handle_pointer_event(pen_event(InputEventType::PointerMove, *point));
    }
    let packet = engine.handle_pointer_event(pen_event(InputEventType::PointerUp, *points.last().unwrap()));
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

fn snapshot() -> String {
    let mut cases = Vec::new();
    for (tool_name, tool) in TOOLS {
        for seq in SEQUENCES {
            let case = format!("{tool_name}__{seq}");
            let items = committed_items(tool.clone(), &sequence(seq), &case);
            cases.push(serde_json::json!({ "case": case, "items": items }));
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
