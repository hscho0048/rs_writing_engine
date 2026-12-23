//! Golden-image gate for the reference renderer.
//!
//! `ink_path_parity.rs` proves the engine builds the same path STRINGS the
//! frontend's JS builders do. This proves the reference renderer turns those
//! strings into the same PIXELS it did last time anyone looked — byte for byte,
//! against PNGs committed under `tests/fixtures/reference_png/`.
//!
//! It reuses the same frozen corpus (`tests/fixtures/ink_path/cases.json`), so a
//! case here is the same stroke a case there is, and a failure localizes to
//! rasterization rather than to geometry.
//!
//! **A changed golden is a reviewed decision.** Nothing regenerates on its own;
//! a differing render fails and says what to look at. To accept a deliberate
//! appearance change, look at the new image, then:
//!
//! ```text
//! WRITE_REFERENCE_PNG=1 cargo test --features reference-renderer --test reference_png
//! ```
//!
//! and commit the diff as part of the change that caused it.
//!
//! Runs only under `cargo test --features reference-renderer`; without the
//! feature this file compiles to nothing.
#![cfg(feature = "reference-renderer")]

use std::path::PathBuf;

use writing_engine::geometry::Rect;
use writing_engine::render::ink_path::build_ink_path_for;
use writing_engine::render::reference::render_page;
use writing_engine::render::render_item::{RenderItem, RenderPoint};
use writing_engine::render::render_layer::RenderLayerKind;
use writing_engine::stroke::stroke_style::BlendMode;
use writing_engine::tool::tool_type::ToolType;

/// One page for every case, big enough for the widest fixture (points span
/// x 10..581, y 10..260; the widest tool is a 14-unit highlighter). Fixed rather
/// than per-case bounds so `frontend/tests/reference-render-parity.cjs` can
/// render into the identical grid without re-deriving it.
const PAGE_WIDTH: f32 = 600.0;
const PAGE_HEIGHT: f32 = 280.0;
/// Two, so the goldens carry the sub-pixel detail a 1x render would round away.
const SCALE: f32 = 2.0;
/// The colour every case is drawn in. Opaque and mid-dark, so an alpha bug
/// shows up as a visible shift rather than as noise near black.
const INK: &str = "#1D3F8F";

fn fixtures() -> serde_json::Value {
    let path: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "fixtures",
        "ink_path",
        "cases.json",
    ]
    .iter()
    .collect();
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("missing fixture {}: {error}", path.display()));
    serde_json::from_str(&text).expect("fixture is valid JSON")
}

fn golden_path(name: &str) -> PathBuf {
    [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "fixtures",
        "reference_png",
        &format!("{name}.png"),
    ]
    .iter()
    .collect()
}

fn tool_from(name: &str) -> ToolType {
    serde_json::from_value(serde_json::Value::String(name.to_string()))
        .unwrap_or_else(|error| panic!("unknown tool `{name}`: {error}"))
}

/// The item recipe. `frontend/tests/reference-render-parity.cjs` builds the same
/// one field for field — the two have to agree or the comparison is between two
/// different strokes. Keep them in step.
fn item_for(case: &serde_json::Value) -> RenderItem {
    let name = case["name"].as_str().expect("case name");
    let tool = tool_from(case["tool"].as_str().expect("case tool"));
    let width = case["width"].as_f64().expect("case width") as f32;
    let points: Vec<RenderPoint> =
        serde_json::from_value(case["points"].clone()).expect("case points");

    // The engine's own builder, not the fixture's `expected` strings: this test
    // renders what the engine emits. `ink_path_parity.rs` is what proves those
    // two are the same bytes.
    let nib_follows_tilt = case["nib_follows_tilt"] == true;
    let path = build_ink_path_for(&tool, width, &points, false, 0.0, nib_follows_tilt);
    let bounds = point_bounds(&points);
    RenderItem {
        stroke_id: format!("reference_{name}"),
        // Pencil is pinned to multiply by the engine; the highlighter's tool
        // style carries it. Both are what `RenderItem::from_stroke` produces.
        blend_mode: match tool {
            ToolType::Pencil | ToolType::Highlighter => BlendMode::Multiply,
            _ => BlendMode::Normal,
        },
        grain_seed: (tool == ToolType::Pencil).then(|| format!("reference_{name}")),
        layer: RenderLayerKind::from_tool(&tool, false),
        tool_type: tool,
        color: INK.to_string(),
        width,
        opacity: 1.0,
        points_start: None,
        render_points: points.into(),
        bounding_box: bounds,
        is_preview: false,
        audio_time_ms: None,
        audio_session_id: None,
        text: None,
        path_d: path.as_ref().map(|path| path.d.as_str().into()),
        path_joins: path
            .as_ref()
            .filter(|path| !path.joins.is_empty())
            .map(|path| path.joins.as_str().into()),
        path_fill: path.as_ref().is_some_and(|path| path.fill),
        text_rotation: 0.0,
        text_bold: false,
        point_widths: false,
        nib_follows_tilt,
    }
}

fn point_bounds(points: &[RenderPoint]) -> Rect {
    let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for point in points {
        left = left.min(point.x);
        top = top.min(point.y);
        right = right.max(point.x);
        bottom = bottom.max(point.y);
    }
    Rect::new(left, top, (right - left).max(1.0), (bottom - top).max(1.0))
}

#[test]
fn every_fixture_case_renders_to_its_committed_golden() {
    let regenerate = std::env::var_os("WRITE_REFERENCE_PNG").is_some();
    let data = fixtures();
    let cases = data["cases"].as_array().expect("cases array");
    assert!(!cases.is_empty(), "the corpus is empty");

    let mut missing = Vec::new();
    let mut differing = Vec::new();
    let mut written = 0;

    for case in cases {
        let name = case["name"].as_str().expect("case name");
        let pixmap = render_page(&[item_for(case)], PAGE_WIDTH, PAGE_HEIGHT, SCALE);
        let rendered = pixmap.encode_png().expect("the pixmap encodes as PNG");
        let path = golden_path(name);

        if regenerate {
            std::fs::create_dir_all(path.parent().expect("a parent directory"))
                .expect("the golden directory is creatable");
            std::fs::write(&path, &rendered).expect("the golden is writable");
            written += 1;
            continue;
        }

        match std::fs::read(&path) {
            Err(_) => missing.push(name.to_string()),
            Ok(golden) if golden != rendered => {
                // Decode both and report where, so a reviewer knows whether this
                // is a nudge or a different stroke before opening an image.
                differing.push(format!("{name} ({})", describe_difference(&golden, &rendered)));
            }
            Ok(_) => (),
        }
    }

    if regenerate {
        println!("wrote {written} reference PNGs — review them before committing");
        return;
    }
    assert!(
        missing.is_empty(),
        "no committed golden for: {}\n\
         Generate them once with `WRITE_REFERENCE_PNG=1 cargo test --features \
         reference-renderer --test reference_png`, look at the images, then commit them.",
        missing.join(", ")
    );
    assert!(
        differing.is_empty(),
        "the reference renderer no longer draws its committed goldens:\n  {}\n\
         If the change is intended, review the new images and regenerate with \
         WRITE_REFERENCE_PNG=1 in the same commit.",
        differing.join("\n  ")
    );
}

/// A one-line summary of how two encodings of the same page differ, so a failure
/// says "12 px moved by 3" rather than only "the bytes differ".
fn describe_difference(golden: &[u8], rendered: &[u8]) -> String {
    let (Some(golden), Some(rendered)) = (
        tiny_skia::Pixmap::decode_png(golden).ok(),
        tiny_skia::Pixmap::decode_png(rendered).ok(),
    ) else {
        return "one side is not decodable PNG".to_string();
    };
    if golden.width() != rendered.width() || golden.height() != rendered.height() {
        return format!(
            "{}x{} golden vs {}x{} render",
            golden.width(),
            golden.height(),
            rendered.width(),
            rendered.height()
        );
    }
    let mut changed = 0_usize;
    let mut worst = 0_u8;
    for (a, b) in golden.data().iter().zip(rendered.data()) {
        let delta = a.abs_diff(*b);
        if delta > 0 {
            changed += 1;
            worst = worst.max(delta);
        }
    }
    format!("{changed} channel samples differ, worst by {worst}/255")
}

// The renderer is only authoritative if it actually drew the stroke. A page of
// transparent pixels would satisfy a golden comparison forever.
#[test]
fn no_fixture_case_renders_an_empty_page() {
    let data = fixtures();
    for case in data["cases"].as_array().expect("cases array") {
        let name = case["name"].as_str().expect("case name");
        let pixmap = render_page(&[item_for(case)], PAGE_WIDTH, PAGE_HEIGHT, SCALE);
        let inked = pixmap
            .pixels()
            .iter()
            .filter(|pixel| pixel.alpha() > 0)
            .count();
        assert!(inked > 0, "{name} drew nothing");
    }
}
