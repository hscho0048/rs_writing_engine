//! W8 hot-path benches. `#[ignore]`d — timing, not correctness. Run with
//! `cargo test --release --test hot_path_bench -- --ignored --nocapture --test-threads=1`.

use std::time::Instant;

use writing_engine::eraser::scribble::scribble_targets;
use writing_engine::geometry::Point;
use writing_engine::shape::hold_snap::HoldSnap;
use writing_engine::stroke::stroke_point::StrokePoint;
use writing_engine::{EraserMode, InputEvent, InputEventType, PointerType, ToolType, WritingEngine};

const RUNS: usize = 15;

fn event(kind: InputEventType, pointer_id: u64, x: f32, y: f32, ts: u64) -> InputEvent {
    let mut event = InputEvent::new(
        kind,
        "document_001",
        "page_001",
        pointer_id,
        PointerType::Pen,
        x,
        y,
        ts,
    );
    event.pressure = Some(0.5);
    event
}

fn kind_at(index: u64, last: u64) -> InputEventType {
    match index {
        0 => InputEventType::PointerDown,
        i if i == last => InputEventType::PointerUp,
        _ => InputEventType::PointerMove,
    }
}

/// 500 short horizontal pen strokes in a 20 x 25 grid (30 points each, ~36 units).
fn page_with_500_strokes() -> WritingEngine {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
    engine.set_tool(ToolType::Pen);
    let mut ts = 1;
    for row in 0..25 {
        for col in 0..20 {
            let (x0, y) = (20.0 + col as f32 * 52.0, 40.0 + row as f32 * 74.0);
            for i in 0..30u64 {
                engine.handle_pointer_event(event(kind_at(i, 29), 1, x0 + i as f32 * 1.25, y, ts));
                ts += 4;
            }
        }
    }
    engine
}

fn report(name: &str, mut samples: Vec<f64>) {
    samples.sort_by(f64::total_cmp);
    println!(
        "BENCH {name}: median {:.3} ms (min {:.3}, max {:.3}) over {} runs",
        samples[samples.len() / 2],
        samples[0],
        samples[samples.len() - 1],
        samples.len()
    );
}

/// Diagonal eraser drag across the whole grid: down, 60 moves, up.
fn eraser_drag(mode: EraserMode) -> Vec<f64> {
    let mut touched = 0;
    let samples = (0..RUNS)
        .map(|_| {
            let mut engine = page_with_500_strokes();
            engine.set_tool(ToolType::Eraser);
            let start = Instant::now();
            for i in 0..=61u64 {
                let t = i as f32 / 61.0;
                let mut e = event(kind_at(i, 61), 2, 20.0 + t * 1040.0, 40.0 + t * 1780.0, 100_000 + i * 8);
                e.eraser_mode = mode.clone();
                let packet = engine.handle_pointer_event(e);
                touched += packet.deleted_stroke_ids.len();
            }
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    println!("  strokes erased or split per run: {}", touched / RUNS);
    samples
}

#[test]
#[ignore]
fn eraser_drag_500_partial() {
    report("eraser_drag_500_partial (62 events)", eraser_drag(EraserMode::Partial));
}

#[test]
#[ignore]
fn eraser_drag_500_stroke() {
    report("eraser_drag_500_stroke (62 events)", eraser_drag(EraserMode::Stroke));
}

/// A 400-point zig-zag over the left half of the grid.
fn zigzag() -> Vec<StrokePoint> {
    (0..400)
        .map(|i| {
            let leg = i / 20;
            let t = (i % 20) as f32 / 19.0;
            let x = if leg % 2 == 0 { 20.0 + t * 500.0 } else { 520.0 - t * 500.0 };
            StrokePoint::new(x, 40.0 + i as f32 * 2.2, i as u64 * 4)
        })
        .collect()
}

#[test]
#[ignore]
fn scribble_erase_500() {
    let engine = page_with_500_strokes();
    let page = engine.document().get_page("page_001").unwrap();
    let points = zigzag();
    let samples = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..20 {
                std::hint::black_box(scribble_targets(page, &points, 2.0));
            }
            start.elapsed().as_secs_f64() * 1000.0 / 20.0
        })
        .collect();
    report("scribble_erase_500 (targets per call)", samples);
}

/// A long scrawl no fitter accepts (1500 points), then 100 still samples at its end.
#[test]
#[ignore]
fn hold_snap_100_still() {
    let stroke: Vec<StrokePoint> = (0..1500)
        .map(|i| {
            let t = i as f32 * 0.02;
            StrokePoint::new(300.0 + t.sin() * 80.0 + t * 3.0, 300.0 + (t * 1.7).cos() * 60.0, i as u64 * 4)
        })
        .collect();
    let end = Point::new(stroke[1499].x, stroke[1499].y);
    let samples = (0..RUNS)
        .map(|_| {
            let mut snap = HoldSnap::new(end, 0);
            let start = Instant::now();
            for i in 0..100u64 {
                snap.track(end, 1_000 + i * 4, 400, &stroke);
            }
            assert!(snap.snapped.is_none(), "the scrawl must not snap");
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    report("hold_snap_100_still (1500-pt stroke, 100 samples)", samples);
}

/// Full-page packets over a warm tessellation cache.
#[test]
#[ignore]
fn tessellation_hit() {
    let mut engine = page_with_500_strokes();
    engine.render_page("page_001");
    let samples = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            for _ in 0..50 {
                std::hint::black_box(engine.render_page("page_001"));
            }
            start.elapsed().as_secs_f64() * 1000.0 / 50.0
        })
        .collect();
    report("tessellation_hit (per full-page packet)", samples);
}

/// Write-then-erase cycles on the 500-stroke page: commit a stroke, then an
/// eraser tap on empty paper (a hit query that finds nothing). Measures what a
/// commit costs the next query — an index rebuild, or not.
#[test]
#[ignore]
fn commit_then_query_500() {
    let samples = (0..RUNS)
        .map(|_| {
            let mut engine = page_with_500_strokes();
            let mut ts = 200_000;
            let start = Instant::now();
            for cycle in 0..50u64 {
                engine.set_tool(ToolType::Pen);
                for i in 0..30u64 {
                    let x = 30.0 + i as f32 * 1.25;
                    engine.handle_pointer_event(event(kind_at(i, 29), 1, x, 1880.0 + cycle as f32 * 0.1, ts));
                    ts += 4;
                }
                engine.set_tool(ToolType::Eraser);
                for i in 0..2u64 {
                    engine.handle_pointer_event(event(kind_at(i, 1), 2, 1070.0, 1900.0, ts));
                    ts += 4;
                }
            }
            start.elapsed().as_secs_f64() * 1000.0 / 50.0
        })
        .collect();
    report("commit_then_query_500 (per write+tap cycle)", samples);
}

/// The pen hot path itself: 200 strokes of 30 events each on an empty page —
/// per-event dispatch, latch and preview, no page scans.
#[test]
#[ignore]
fn pen_events_6000() {
    let samples = (0..RUNS)
        .map(|_| {
            let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);
            engine.set_tool(ToolType::Pen);
            let mut ts = 1;
            let start = Instant::now();
            for stroke in 0..200u64 {
                let y = 40.0 + (stroke % 25) as f32 * 70.0;
                for i in 0..30u64 {
                    engine.handle_pointer_event(event(kind_at(i, 29), 1, 20.0 + i as f32 * 3.0, y, ts));
                    ts += 4;
                }
            }
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    report("pen_events_6000 (200 strokes x 30 events)", samples);
}
