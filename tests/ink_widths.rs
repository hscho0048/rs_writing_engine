//! How thick pen, pencil and fountain pen ink is drawn: a pressing pen at its own
//! widths, a pencil laid down at its shading width, and a fountain pen the same
//! after its page is turned.

use writing_engine::eraser::hit_test::stroke_intersects_circle;
use writing_engine::eraser::stroke_splitter::split_stroke_at_eraser_contacts;
use writing_engine::geometry::Point;
use writing_engine::render::render_item::RenderItem;
use writing_engine::storage::page_data::PageData;
use writing_engine::stroke::stroke::Stroke;
use writing_engine::stroke::stroke_point::StrokePoint;
use writing_engine::{InputEvent, InputEventType, PointerType, StrokeStyle, ToolType, WritingEngine};

fn style(tool: &ToolType, width: f32, strength: f32) -> StrokeStyle {
    let mut style = WritingEngine::default_style_for_tool(tool);
    style.width = width;
    style.pressure_enabled = true;
    style.pressure_sensitivity = strength;
    style.tilt_enabled = true;
    style.tilt_dynamics = true;
    style
}

/// A straight horizontal stroke with the given pressures and one tilt.
fn stroke(tool: ToolType, style: StrokeStyle, pressures: &[f32], tilt: (f32, f32)) -> Stroke {
    let points = pressures
        .iter()
        .enumerate()
        .map(|(i, &pressure)| {
            let mut point = StrokePoint::new(100.0 + 6.0 * i as f32, 100.0, 8 * i as u64);
            point.pressure = pressure;
            (point.tilt_x, point.tilt_y) = tilt;
            point
        })
        .collect();
    Stroke::new("s".into(), "p".into(), tool, style, points, 0)
}

/// The mean width the committed stroke is drawn at.
fn drawn_width(stroke: &Stroke) -> f32 {
    let item = RenderItem::from_stroke(stroke, false);
    if !item.path_fill {
        return item.width;
    }
    item.render_points.iter().map(|point| point.width).sum::<f32>() / item.render_points.len() as f32
}

/// A mouse or a finger has no pressure: every tool draws at the width set, whatever
/// the device. A pen still draws at its pressure.
#[test]
fn a_pointer_without_pressure_draws_at_the_width_set() {
    let widths = |tool: ToolType, pointer: PointerType, pressure: Option<f32>| {
        let mut engine = WritingEngine::new("doc", "page", 720.0, 960.0);
        engine.set_tool(tool.clone());
        engine.set_style(style(&tool, 5.0, 1.0));
        for (index, kind) in [InputEventType::PointerDown, InputEventType::PointerMove, InputEventType::PointerUp].into_iter().enumerate() {
            let mut event = InputEvent::new(
                kind, "doc", "page", 1, pointer.clone(), 100.0 + 30.0 * index as f32, 100.0, 1_000 + 8 * index as u64,
            );
            event.pressure = pressure;
            event.allow_touch_drawing = true;
            engine.handle_pointer_event(event);
        }
        let packet = engine.render_page("page");
        packet.render_items[0].render_points.iter().map(|point| point.width).collect::<Vec<_>>()
    };
    for tool in [ToolType::Ballpoint, ToolType::FountainPen, ToolType::Pencil] {
        for pointer in [PointerType::Mouse, PointerType::Touch] {
            assert!(widths(tool.clone(), pointer, None).iter().all(|&width| width == 5.0), "{tool:?}");
        }
        assert!(widths(tool.clone(), PointerType::Pen, Some(0.3)).iter().all(|&width| width < 5.0), "{tool:?}");
    }
}

/// Two pens with different pressure scales write alike once each has its exponent
/// (frontend pen-pressure.js); a push during a stroke waits for the next one.
#[test]
fn the_pressure_exponent_brings_two_pens_to_one_scale() {
    let mut engine = WritingEngine::new("doc", "page", 720.0, 960.0);
    engine.set_tool(ToolType::Ballpoint);
    engine.set_style(style(&ToolType::Ballpoint, 1.0, 2.0));
    let mut write = |exponent: f32, during: Option<f32>, pointer: PointerType, pressure: f32| {
        engine.set_pressure_exponent(exponent);
        for (index, kind) in [InputEventType::PointerDown, InputEventType::PointerMove, InputEventType::PointerUp].into_iter().enumerate() {
            let mut event = InputEvent::new(
                kind, "doc", "page", 1, pointer.clone(), 100.0 + 30.0 * index as f32, 100.0, 1_000 + 8 * index as u64,
            );
            event.pressure = Some(pressure);
            engine.handle_pointer_event(event);
            if let Some(during) = during {
                engine.set_pressure_exponent(during);
            }
        }
        let point = engine.render_page("page").render_items.last().unwrap().render_points[1].clone();
        (point.pressure, point.width)
    };
    let surface = write(1.0, None, PointerType::Pen, 0.6);
    let tablet = write(0.6f32.ln() / 0.09f32.ln(), None, PointerType::Pen, 0.09);
    assert!((surface.0 - tablet.0).abs() < 1e-3 && (surface.1 - tablet.1).abs() < 1e-3, "{surface:?} {tablet:?}");
    let latched = write(0.5, Some(1.0), PointerType::Pen, 0.25);
    assert!((latched.0 - 0.5).abs() < 1e-3, "{latched:?}");
    assert_eq!(write(f32::NAN, None, PointerType::Pen, 0.3).0, 0.3);
}

#[test]
fn a_pen_thinner_than_one_gets_thinner_and_wider_with_pressure() {
    for width in [0.1, 0.3, 0.7] {
        let drawn = |pressure: f32| {
            drawn_width(&stroke(ToolType::Ballpoint, style(&ToolType::Ballpoint, width, 2.0), &[pressure; 6], (0.0, 0.0)))
        };
        assert!(drawn(0.1) < drawn(0.5) && drawn(0.5) < drawn(0.95), "{width}");
        assert!(drawn(0.1) >= width * 0.2 && drawn(0.95) <= width * 1.3, "{width}: {} {}", drawn(0.1), drawn(0.95));
    }
}

#[test]
fn a_firmer_pen_stroke_is_never_drawn_thinner() {
    for width in [1.0, 2.0, 3.0] {
        let drawn = |low: f32, peak: f32| {
            let pressures = [low, (low + peak) / 2.0, peak, peak, (low + peak) / 2.0, low];
            drawn_width(&stroke(ToolType::Ballpoint, style(&ToolType::Ballpoint, width, 2.0), &pressures, (0.0, 0.0)))
        };
        let widths: Vec<f32> = [(0.1, 0.2), (0.2, 0.35), (0.35, 0.45), (0.4, 0.6), (0.6, 0.9)]
            .map(|(low, peak)| drawn(low, peak))
            .into();
        assert!(widths.windows(2).all(|pair| pair[0] < pair[1]), "{width}px: {widths:?}");
    }
}

#[test]
fn a_pen_stroke_keeps_its_kind_while_it_grows_and_when_it_is_cut() {
    // Its steady middle too, which the eraser can leave on its own.
    let pressures = [0.05, 0.12, 0.2, 0.2, 0.2, 0.33, 0.38, 0.42, 0.46, 0.5];
    for length in 2..=pressures.len() {
        for part in [&pressures[..length], &pressures[pressures.len() - length..], &pressures[2..4]] {
            let pen = stroke(ToolType::Ballpoint, style(&ToolType::Ballpoint, 1.0, 2.0), part, (0.0, 0.0));
            assert!(RenderItem::from_stroke(&pen, false).path_fill, "{part:?}");
        }
    }
}

#[test]
fn ink_saved_at_the_original_strength_and_mouse_ink_keep_the_plain_path() {
    let plain = |strength: f32, pressures: &[f32]| {
        let pen = stroke(ToolType::Ballpoint, style(&ToolType::Ballpoint, 2.0, strength), pressures, (0.0, 0.0));
        !RenderItem::from_stroke(&pen, false).path_fill
    };
    assert!(plain(1.0, &[0.2, 0.3, 0.35, 0.3]));
    assert!(plain(2.0, &[1.0; 4]));
}

#[test]
fn a_pencil_laid_down_steadily_is_drawn_at_its_shading_width() {
    for pressure_enabled in [true, false] {
        let drawn = |tilt| {
            let mut style = style(&ToolType::Pencil, 3.0, 1.0);
            style.pressure_enabled = pressure_enabled;
            drawn_width(&stroke(ToolType::Pencil, style, &[0.5; 12], tilt))
        };
        let (grip, laid_down) = (drawn((24.0, 13.0)), drawn((40.0, 40.0)));
        assert!(laid_down > grip * 1.5, "pressure {pressure_enabled}: {grip} {laid_down}");
    }
}

#[test]
fn turning_the_page_does_not_change_fountain_pen_ink() {
    let mut page = PageData::new("p", 1000.0, 1000.0);
    let pen = style(&ToolType::FountainPen, 5.0, 1.0);
    page.add_stroke(stroke(ToolType::FountainPen, pen, &[0.5; 12], (29.0, 1.0)));
    // The ribbon's extent across and along the stroke, whichever way it runs.
    let extent = |page: &PageData| {
        let item = RenderItem::from_stroke(&page.strokes[0], false);
        let path = item.path_d.expect("a ribbon").to_string();
        let numbers: Vec<Vec<f64>> = path
            .split(['M', 'L', 'Z'])
            .filter(|corner| !corner.is_empty())
            .map(|corner| corner.split(',').map(|value| value.parse().unwrap()).collect())
            .collect();
        let span = |axis: usize| {
            let values = numbers.iter().map(|corner| corner[axis]);
            values.clone().fold(f64::MIN, f64::max) - values.fold(f64::MAX, f64::min)
        };
        (span(0), span(1))
    };
    let (along, across) = extent(&page);
    for turn in 1..=4 {
        page.rotate_clockwise();
        let (x, y) = extent(&page);
        let (now_along, now_across) = if turn % 2 == 1 { (y, x) } else { (x, y) };
        assert!(
            (now_along - along).abs() < 0.05 && (now_across - across).abs() < 0.05,
            "turn {turn}: {along}x{across} became {now_along}x{now_across}"
        );
    }
    assert_eq!(page.strokes[0].text_rotation, 0.0, "four turns are none");
}

/// Every width the wet fountain pen stroke shows is the one the commit keeps.
#[test]
fn the_wet_fountain_pen_stroke_has_the_committed_widths() {
    use writing_engine::stroke::stroke_builder::StrokeBuilder;

    for smoothing in [0.0, 0.5] {
        let mut style = style(&ToolType::FountainPen, 5.0, 1.0);
        style.smoothing_level = smoothing;
        let point = |i: usize| {
            let turn = i as f32 * 0.35;
            let mut point = StrokePoint::new(100.0 + 20.0 * turn.cos(), 100.0 + 20.0 * turn.sin(), 8 * i as u64);
            point.pressure = 0.5;
            point.tilt_x = 29.0;
            point
        };
        let mut builder = StrokeBuilder::new("p", ToolType::FountainPen, style, 0);
        builder.add_point(point(0));
        let mut wet: Vec<f32> = RenderItem::from_stroke(&builder.build_preview(), true)
            .render_points.iter().map(|point| point.width).collect();
        builder.mark_preview_emitted();
        for i in 1..24 {
            builder.add_point(point(i));
            let delta = builder.build_preview_delta().expect("a new point");
            wet.truncate(builder.preview_emitted_point_count() - delta.points.len());
            wet.extend(RenderItem::from_stroke(&delta, true).render_points.iter().map(|point| point.width));
        }
        let committed = RenderItem::from_stroke(&builder.finish().unwrap(), false);
        let committed: Vec<f32> = committed.render_points.iter().map(|point| point.width).collect();
        assert_eq!(wet.len(), committed.len());
        for (index, (wet, kept)) in wet.iter().zip(&committed).enumerate() {
            assert!((wet - kept).abs() < 0.02, "smoothing {smoothing}, point {index}: {wet} {kept}");
        }
    }
}

/// The numbers frontend/tests/mac-fixes.test.cjs pins for the wet preview, so the
/// two width models cannot drift apart.
#[test]
fn the_fountain_pen_widths_the_preview_mirrors() {
    let mut pen = style(&ToolType::FountainPen, 5.0, 1.0);
    pen.nib_follows_tilt = true;
    let width = |tilt_x: f32, tilt_y: f32| {
        let mut point = StrokePoint::new(0.0, 0.0, 0);
        point.pressure = 0.5;
        (point.tilt_x, point.tilt_y) = (tilt_x, tilt_y);
        // Whichever way it runs: the nib itself is what turns.
        let across = pen.effective_width_for_point(&ToolType::FountainPen, &point, Some(1.0));
        assert_eq!(across, pen.effective_width_for_point(&ToolType::FountainPen, &point, None));
        across
    };
    let (writing, laid_down) = (width(29.0, 1.0), width(40.0, 40.0));
    assert!((writing - 5.666).abs() < 0.01 && (laid_down - 11.741).abs() < 0.01, "{writing} {laid_down}");
}

#[test]
fn laying_the_pen_down_broadens_pencil_and_fountain_pen_but_a_writing_grip_does_not() {
    // Tilts recorded on the device: writing, steep writing, laid down.
    let drawn = |tool: &ToolType, width, tilt| {
        drawn_width(&stroke(tool.clone(), style(tool, width, 1.0), &[0.5; 12], tilt))
    };
    let pencil = |tilt| drawn(&ToolType::Pencil, 3.0, tilt);
    let (writing, steep, laid_down) = (pencil((23.0, 1.0)), pencil((35.0, 20.0)), pencil((40.0, 40.0)));
    assert!((steep / writing - 1.0).abs() < 0.1, "{writing} {steep}");
    assert!(laid_down > steep * 2.0, "{steep} {laid_down}");
    // One lean direction, so the nib effect is the same.
    let fountain = |tilt| drawn(&ToolType::FountainPen, 5.0, tilt);
    let (writing, laid_down) = (fountain((21.0, 21.0)), fountain((40.0, 40.0)));
    assert!(laid_down > writing * 1.5, "{writing} {laid_down}");
}

#[test]
fn a_pen_stroke_has_no_thin_neck_where_it_lands_and_lifts() {
    // Pressures of a real stroke: up from 0.17 and down from 0.44 to 0.22 within
    // less than the pen's width.
    let mut pressures = vec![0.17, 0.35, 0.5];
    pressures.extend([0.58; 14]);
    pressures.extend([0.5, 0.44, 0.22]);
    let mut pen = stroke(ToolType::Ballpoint, style(&ToolType::Ballpoint, 4.0, 2.0), &pressures, (0.0, 0.0));
    for (i, point) in pen.points.iter_mut().enumerate() {
        point.x = 100.0 + 1.2 * i as f32;
    }
    pen.refresh_metrics();
    let path = RenderItem::from_stroke(&pen, false).path_joins.expect("a ribbon").to_string();
    // Every join disc starts "Mx,y" at its right edge and names its radius: "Ar,r".
    let radii: Vec<f64> = path
        .split('A')
        .skip(1)
        .map(|arc| arc.split([',', ' ']).next().unwrap().parse().unwrap())
        .collect();
    let widest = radii.iter().copied().fold(0.0, f64::max);
    let thinnest = radii.iter().copied().fold(f64::MAX, f64::min);
    assert!(thinnest > widest * 0.8, "{thinnest} {widest}");
}

#[test]
fn an_eraser_drawn_across_a_shading_pencil_leaves_a_gap() {
    let pencil = stroke(ToolType::Pencil, style(&ToolType::Pencil, 10.0, 1.0), &[0.5; 40], (40.0, 40.0));
    let half = drawn_width(&pencil) * 0.5;
    assert!(half > 10.0, "{half}");
    let radius = 6.0;
    let edge = Point::new(200.0, 100.0 + half + radius - 0.5);
    assert!(stroke_intersects_circle(&pencil, edge, radius), "it touches the visible edge");
    let beyond = Point::new(200.0, 100.0 + half + radius + 0.5);
    assert!(!stroke_intersects_circle(&pencil, beyond, radius));

    let pieces = split_stroke_at_eraser_contacts(&pencil, &[Point::new(200.0, 100.0)], radius).unwrap();
    assert_eq!(pieces.len(), 2);
    // Each piece ends in a round cap as wide as the ink.
    let gap = pieces[1].points[0].x - pieces[0].points.last().unwrap().x - 2.0 * half;
    assert!((gap - 2.0 * radius).abs() < 0.5, "{gap}");
}

/// How thick a straight fountain pen stroke is drawn, by its heading and the
/// pen's lean, both in degrees.
fn fountain_thickness(heading: f32, lean: (f32, f32), saved_before: bool) -> f64 {
    use writing_engine::stroke::stroke_builder::StrokeBuilder;

    let (sin, cos) = heading.to_radians().sin_cos();
    let mut builder = StrokeBuilder::new("p", ToolType::FountainPen, style(&ToolType::FountainPen, 5.0, 1.0), 0);
    for i in 0..30 {
        let along = 4.0 * i as f32;
        let mut point = StrokePoint::new(200.0 + along * cos, 200.0 + along * sin, 8 * i as u64);
        point.pressure = 0.5;
        (point.tilt_x, point.tilt_y) = lean;
        builder.add_point(point);
    }
    let mut stroke = builder.finish().unwrap();
    if saved_before {
        // As a note from before the nib could turn stores it.
        let mut json = serde_json::to_value(&stroke).unwrap();
        assert!(json["style"].as_object_mut().unwrap().remove("nib_follows_tilt").is_some());
        stroke = serde_json::from_value(json).unwrap();
    }
    let path = RenderItem::from_stroke(&stroke, false).path_d.expect("a ribbon").to_string();
    let across: Vec<f64> = path
        .split(['M', 'L', 'Z'])
        .filter(|corner| !corner.is_empty())
        .map(|corner| {
            let (x, y) = corner.split_once(',').unwrap();
            y.parse::<f64>().unwrap() * f64::from(cos) - x.parse::<f64>().unwrap() * f64::from(sin)
        })
        .collect();
    across.iter().copied().fold(f64::MIN, f64::max) - across.iter().copied().fold(f64::MAX, f64::min)
}

#[test]
fn the_flat_nib_turns_with_the_lean_of_the_pen() {
    // Leaning right, the edge lies level: broad downstrokes, thin crossbars. Leaning
    // down it is the other way round, and in between, in between.
    let (right, diagonal, down) = ((35.0, 0.0), (27.0, 27.0), (0.0, 35.0));
    let downstroke = |lean| fountain_thickness(90.0, lean, false);
    assert!(downstroke(right) > 6.0, "{}", downstroke(right));
    assert!(downstroke(down) < downstroke(right) * 0.35, "{}", downstroke(down));
    assert!(downstroke(diagonal) < downstroke(right) * 0.85 && downstroke(diagonal) > 3.0);
    assert!((fountain_thickness(0.0, down, false) - downstroke(right)).abs() < 0.1);
}

#[test]
fn a_level_stroke_at_a_writing_grip_does_not_vanish() {
    // The pen leans right, so the nib lies level too: its short side draws.
    for lean in [(23.0, 1.0), (29.0, 0.0), (24.0, 13.0), (21.0, 21.0)] {
        let along: f32 = lean.1 / lean.0;
        let thickness = fountain_thickness(along.atan().to_degrees(), lean, false);
        assert!(thickness > 1.5 && thickness < 2.6, "{lean:?}: {thickness}");
    }
}

#[test]
fn fountain_pen_ink_saved_before_keeps_its_fixed_nib() {
    for lean in [(35.0, 0.0), (0.0, 35.0), (-25.0, 25.0)] {
        // Thinnest along the one fixed angle, -37.5 degrees, however the pen leaned.
        assert!(fountain_thickness(-37.5, lean, true) < 0.2);
        assert!(fountain_thickness(52.5, lean, true) > 5.0);
    }
}

#[test]
fn the_eraser_reaches_the_visible_edge_of_turning_nib_ink() {
    let mut pen = style(&ToolType::FountainPen, 8.0, 1.0);
    pen.nib_follows_tilt = true;
    // Downwards with the pen leaning right: the nib's whole long side draws.
    let mut ink = stroke(ToolType::FountainPen, pen, &[0.5; 30], (23.0, 1.0));
    for (i, point) in ink.points.iter_mut().enumerate() {
        (point.x, point.y) = (100.0, 100.0 + 6.0 * i as f32);
    }
    ink.refresh_metrics();
    let half = RenderItem::from_stroke(&ink, false)
        .path_d
        .expect("a ribbon")
        .split(['M', 'L', 'Z'])
        .filter_map(|corner| corner.split_once(','))
        .map(|(x, _)| x.parse::<f32>().unwrap() - 100.0)
        .fold(0.0, f32::max);
    assert!(stroke_intersects_circle(&ink, Point::new(100.0 + half + 5.8, 180.0), 6.0), "{half}");
    assert!(!stroke_intersects_circle(&ink, Point::new(100.0 + half + 6.4, 180.0), 6.0), "{half}");
}

#[test]
fn pencil_ink_saved_before_keeps_its_width_and_shade() {
    let look = |tilt, new_ink| {
        let mut style = style(&ToolType::Pencil, 3.0, 1.0);
        style.nib_follows_tilt = new_ink;
        let item = RenderItem::from_stroke(&stroke(ToolType::Pencil, style, &[0.5; 12], tilt), false);
        (item.render_points[5].width, item.opacity)
    };
    // Widths and opacities of the pencil before its point and side were told apart.
    for (tilt, width, opacity) in [((3.0, 0.0), 2.463, 0.96), ((24.0, 13.0), 2.614, 0.96), ((40.0, 40.0), 7.198, 0.775)] {
        let saved = look(tilt, false);
        assert!((saved.0 - width).abs() < 0.02 && (saved.1 - opacity).abs() < 0.01, "{tilt:?}: {saved:?}");
    }
    assert!(look((3.0, 0.0), true).0 < 1.8 && look((40.0, 40.0), true).1 < 0.45);
}

#[test]
fn the_pencils_point_keeps_its_share_of_the_width_at_any_pressure_strength() {
    for strength in [0.5, 1.0, 2.0] {
        for width in [3.0, 12.0] {
            let mut pencil = style(&ToolType::Pencil, width, strength);
            pencil.nib_follows_tilt = true;
            let drawn = |tilt_x: f32| {
                let mut point = StrokePoint::new(0.0, 0.0, 0);
                (point.pressure, point.tilt_x) = (0.5, tilt_x);
                pencil.effective_width_for_point(&ToolType::Pencil, &point, None)
            };
            let share = drawn(2.0) / drawn(0.0);
            assert!((share - 0.65).abs() < 0.02, "strength {strength}, width {width}: {share}");
        }
    }
}

/// The pencil's grain is worked out from the render points: they must come back from a
/// saved note as they were, in any colour, and carry no pressure with the setting off.
#[test]
fn a_saved_pencil_stroke_comes_back_with_the_points_it_was_drawn_from() {
    use writing_engine::{InputEvent, InputEventType, PointerType, WritingEngine};
    let mut engine = WritingEngine::new("document_1", "Note", 720.0, 960.0);
    let page = engine.document().pages[0].page_id.clone();
    for (index, pressure_on) in [true, false].into_iter().enumerate() {
        engine.set_tool(ToolType::Pencil);
        let mut style = WritingEngine::default_style_for_tool(&ToolType::Pencil);
        style.color = "#2563eb".into();
        style.pressure_enabled = pressure_on;
        engine.set_style(style);
        for step in 0..30u64 {
            let kind = match step {
                0 => InputEventType::PointerDown,
                29 => InputEventType::PointerUp,
                _ => InputEventType::PointerMove,
            };
            let mut event = InputEvent::new(
                kind, "document_1", &page, 1, PointerType::Pen,
                40.3 + 7.7 * step as f32, 100.0 + 200.0 * index as f32, 1 + step * 8,
            );
            event.pressure = Some(0.2 + 0.02 * step as f32);
            event.tilt_x = Some(31.0);
            engine.handle_pointer_event(event);
        }
    }
    let drawn = engine.render_page(&page).render_items;
    let json = engine.save_document_json().unwrap();
    let mut opened = WritingEngine::load_document_json(&json).unwrap();
    let again = opened.render_page(&page).render_items;
    assert_eq!(drawn.len(), 2);
    assert_eq!(drawn, again);
    assert!(drawn.iter().all(|item| item.color == "#2563eb"));
    assert!(drawn[0].render_points.iter().any(|point| point.pressure < 0.6));
    assert!(drawn[1].render_points.iter().all(|point| point.pressure == 1.0));
}
