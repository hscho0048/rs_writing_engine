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
use writing_engine::{StrokeStyle, ToolType, WritingEngine};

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
    let pen = style(&ToolType::FountainPen, 5.0, 1.0);
    let width = |direction: f32| {
        let mut point = StrokePoint::new(0.0, 0.0, 0);
        point.pressure = 0.5;
        (point.tilt_x, point.tilt_y) = (29.0, 1.0);
        pen.effective_width_for_point(&ToolType::FountainPen, &point, Some(direction))
    };
    let (across, down) = (width(0.0), width(std::f32::consts::FRAC_PI_2));
    assert!((across - 3.241).abs() < 0.01 && (down - 7.080).abs() < 0.01, "{across} {down}");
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
