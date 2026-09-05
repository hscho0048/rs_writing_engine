//! Byte-level parity gate for the Rust ink path port (v2-2a).
//!
//! The frontend's JS ribbon builders are the oracle. `frontend/scripts/
//! gen-ink-path-fixtures.cjs` runs them for real and freezes both the inputs and
//! the exact `d` strings they produced into `tests/fixtures/ink_path/`. These
//! tests replay that corpus through `writing_engine::render::ink_path` and
//! require the strings to match **byte for byte** — not within a tolerance.
//!
//! A failure here means the engine would draw ink that differs from what the
//! host draws today. Fix the port; do not relax the comparison.

use std::path::PathBuf;

use writing_engine::render::ink_path::{
    build_ink_path, fountain_ribbon_path, points_to_path, stroke_has_width_variation,
    variable_width_ribbon, InkPoint, FOUNTAIN_NIB_ANGLE,
};
use writing_engine::render::js_number::{js_hypot, js_number_to_string, js_round};
use writing_engine::render::render_item::RenderPoint;
use writing_engine::tool::tool_type::ToolType;

fn fixture(name: &str) -> serde_json::Value {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures", "ink_path", name]
        .iter()
        .collect();
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("missing fixture {}: {error}", path.display()));
    serde_json::from_str(&text).expect("fixture is valid JSON")
}

fn bits(value: &serde_json::Value) -> f64 {
    f64::from_bits(
        value
            .as_str()
            .expect("bit patterns are serialized as strings")
            .parse::<u64>()
            .expect("bit pattern parses as u64"),
    )
}

// --- numeric semantics ------------------------------------------------------

#[test]
fn number_to_string_matches_javascript() {
    let data = fixture("number_format.json");
    for case in data["number_format"].as_array().expect("number_format array") {
        let value = bits(&case["bits"]);
        let expected = case["text"].as_str().expect("expected text");
        assert_eq!(
            js_number_to_string(value),
            expected,
            "String({value:?}) must match JS exactly"
        );
    }
}

#[test]
fn round_matches_javascript() {
    let data = fixture("number_format.json");
    for case in data["round"].as_array().expect("round array") {
        let value = bits(&case["bits"]);
        let expected = bits(&case["rounded"]);
        let actual = js_round(value);
        assert_eq!(
            actual.to_bits(),
            expected.to_bits(),
            "Math.round({value:?}) must match JS bit for bit (got {actual:?})"
        );
    }
}

#[test]
fn hypot_matches_the_v8_builtin() {
    let data = fixture("number_format.json");
    for case in data["hypot"].as_array().expect("hypot array") {
        let a = bits(&case["a"]);
        let b = bits(&case["b"]);
        let expected = bits(&case["hypot"]);
        let actual = js_hypot(a, b);
        assert_eq!(
            actual.to_bits(),
            expected.to_bits(),
            "Math.hypot({a:?}, {b:?}) must match JS bit for bit (got {actual:?})"
        );
    }
}

#[test]
fn fountain_nib_constants_match_javascript() {
    let data = fixture("number_format.json");
    let nib = &data["nib"];
    assert_eq!(FOUNTAIN_NIB_ANGLE.to_bits(), bits(&nib["angle"]).to_bits());
    assert_eq!(FOUNTAIN_NIB_ANGLE.cos().to_bits(), bits(&nib["nx"]).to_bits());
    assert_eq!(FOUNTAIN_NIB_ANGLE.sin().to_bits(), bits(&nib["ny"]).to_bits());
}

// --- path parity ------------------------------------------------------------

fn ink_points(case: &serde_json::Value) -> Vec<InkPoint> {
    case["points"]
        .as_array()
        .expect("points array")
        .iter()
        .map(|point| InkPoint {
            // Through f32 first: the real inputs arrive as f32 render points, and
            // the fixture froze f32-exact values for exactly this reason.
            x: point["x"].as_f64().expect("x") as f32 as f64,
            y: point["y"].as_f64().expect("y") as f32 as f64,
            width: point["width"].as_f64().expect("width") as f32 as f64,
        })
        .collect()
}

fn render_points(case: &serde_json::Value) -> Vec<RenderPoint> {
    case["points"]
        .as_array()
        .expect("points array")
        .iter()
        .map(|point| RenderPoint {
            x: point["x"].as_f64().expect("x") as f32,
            y: point["y"].as_f64().expect("y") as f32,
            pressure: point["pressure"].as_f64().expect("pressure") as f32,
            width: point["width"].as_f64().expect("width") as f32,
            speed: 0.0,
            tilt_x: 0.0,
            tilt_y: 0.0,
            azimuth: 0.0,
            altitude: 0.0,
            twist: 0.0,
        })
        .collect()
}

fn tool_of(name: &str) -> ToolType {
    match name {
        "pen" => ToolType::Pen,
        "ballpoint" => ToolType::Ballpoint,
        "fountain_pen" => ToolType::FountainPen,
        "pencil" => ToolType::Pencil,
        "highlighter" => ToolType::Highlighter,
        other => panic!("unknown tool in fixture: {other}"),
    }
}

// render-core.js `baseStrokeWidth`.
fn base_width(width: f64) -> f64 {
    0.75_f64.max(if width == 0.0 { 1.0 } else { width })
}

/// Every fixture case, through the builder its tool actually uses, compared
/// against the frozen JS string.
#[test]
fn every_builder_matches_the_javascript_oracle_byte_for_byte() {
    let data = fixture("cases.json");
    let cases = data["cases"].as_array().expect("cases array");
    assert!(cases.len() >= 20, "corpus should cover 5 tools x 4+ strokes");

    let mut checked = 0usize;
    for case in cases {
        let name = case["name"].as_str().expect("name");
        let tool = case["tool"].as_str().expect("tool");
        let width = base_width(case["width"].as_f64().expect("width") as f32 as f64);
        let points = ink_points(case);
        let expected = &case["expected"];
        let kind = expected["kind"].as_str().expect("kind");

        assert_eq!(
            stroke_has_width_variation(&points),
            expected["has_width_variation"].as_bool().expect("flag"),
            "[{name}] width-variation gate disagrees with the JS"
        );

        match kind {
            "stroked_path" => {
                assert_eq!(
                    points_to_path(&points),
                    expected["path_d"].as_str().expect("path_d"),
                    "[{name}] pointsToPath"
                );
            }
            "fountain_ribbon" => {
                let actual = fountain_ribbon_path(&points, width)
                    .unwrap_or_else(|| panic!("[{name}] expected a fountain ribbon"));
                assert_eq!(actual, expected["path_d"].as_str().expect("path_d"), "[{name}] fountainRibbonPath");
            }
            "variable_ribbon" | "feathered_ribbon" => {
                let feathered = kind == "feathered_ribbon";
                let ribbon = variable_width_ribbon(&points, width, feathered)
                    .unwrap_or_else(|| panic!("[{name}] expected a ribbon"));
                assert_eq!(ribbon.d, expected["path_d"].as_str().expect("path_d"), "[{name}] ribbon d");
                assert_eq!(
                    ribbon.joins,
                    expected["path_joins"].as_str().expect("path_joins"),
                    "[{name}] ribbon joins"
                );
                if feathered {
                    let layers = expected["feather"].as_array().expect("feather layers");
                    assert_eq!(ribbon.feather.len(), layers.len(), "[{name}] feather layer count");
                    for (index, (actual, golden)) in ribbon.feather.iter().zip(layers).enumerate() {
                        assert_eq!(actual.d, golden["d"].as_str().expect("d"), "[{name}] feather[{index}] d");
                        assert_eq!(
                            actual.joins,
                            golden["joins"].as_str().expect("joins"),
                            "[{name}] feather[{index}] joins"
                        );
                        assert_eq!(actual.alpha, golden["alpha"].as_f64().expect("alpha"), "[{name}] feather[{index}] alpha");
                    }
                }
            }
            other => panic!("[{name}] unknown fixture kind {other}"),
        }

        // The dispatcher has to pick the same branch the frontend renderer does —
        // for every ink tool, pencil included. Pencil ships its FOOTPRINT (the
        // widest feather layer, scale 1.00), which is the same string the JS
        // oracle already recorded as `path_d`: the feather stack the host draws
        // on top of it is three re-emissions of these same samples.
        let built = build_ink_path(&tool_of(tool), case["width"].as_f64().expect("width") as f32, &render_points(case));
        match built {
            Some(path) => {
                assert_eq!(path.d, expected["path_d"].as_str().expect("path_d"), "[{name}] build_ink_path d");
                let expected_joins = expected["path_joins"].as_str().unwrap_or("");
                assert_eq!(path.joins, expected_joins, "[{name}] build_ink_path joins");
                assert_eq!(path.fill, kind != "stroked_path", "[{name}] build_ink_path fill");
            }
            None => assert!(
                points.len() < 2,
                "[{name}] build_ink_path returned nothing for a drawable stroke"
            ),
        }
        checked += 1;
    }
    println!("ink path parity: {checked} cases byte-identical to the JS oracle");
}

/// The corpus must actually exercise every tool and every builder branch —
/// a gate that only runs the easy cases is not a gate.
#[test]
fn corpus_covers_every_tool_and_branch() {
    let data = fixture("cases.json");
    let cases = data["cases"].as_array().expect("cases array");
    for tool in ["pen", "ballpoint", "fountain_pen", "pencil", "highlighter"] {
        let count = cases.iter().filter(|case| case["tool"] == tool).count();
        assert!(count >= 4, "{tool} needs at least 4 fixture strokes, has {count}");
    }
    for kind in ["stroked_path", "fountain_ribbon", "variable_ribbon", "feathered_ribbon"] {
        assert!(
            cases.iter().any(|case| case["expected"]["kind"] == kind),
            "corpus never exercises the {kind} branch"
        );
    }
}
