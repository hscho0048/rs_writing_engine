//! Workstream F, Task 1: page images in the engine — model, Image render
//! layer, undo, lasso selection, move/scale/delete/cut and page rotation.

use writing_engine::render::render_layer::RenderLayerKind;
use writing_engine::storage::deserializer::from_json;
use writing_engine::storage::page_data::ImageItem;
use writing_engine::stroke::stroke::Stroke;
use writing_engine::{
    InputEvent, InputEventType, PointerType, RenderPacket, ToolType, WritingEngine,
};

const PAGE: &str = "page_001";

fn engine() -> WritingEngine {
    WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0)
}

fn image(id: &str, x: f32, y: f32, w: f32, h: f32) -> ImageItem {
    ImageItem {
        image_id: id.to_string(),
        asset_id: format!("{id}_1.png"),
        mime: "image/png".to_string(),
        x,
        y,
        width: w,
        height: h,
        rotation: 0.0,
    }
}

fn pen(kind: InputEventType, x: f32, y: f32, ts: u64) -> InputEvent {
    let mut event = InputEvent::new(kind, "document_001", PAGE, 1, PointerType::Pen, x, y, ts);
    event.pressure = Some(0.5);
    event
}

fn gesture(engine: &mut WritingEngine, tool: ToolType, points: &[(f32, f32)]) -> RenderPacket {
    engine.set_tool(tool);
    let (x, y) = points[0];
    engine.handle_pointer_event(pen(InputEventType::PointerDown, x, y, 1));
    for (index, (x, y)) in points[1..points.len() - 1].iter().enumerate() {
        engine.handle_pointer_event(pen(InputEventType::PointerMove, *x, *y, 2 + index as u64));
    }
    let (x, y) = *points.last().unwrap();
    engine.handle_pointer_event(pen(InputEventType::PointerUp, x, y, 100))
}

fn draw(engine: &mut WritingEngine, points: &[(f32, f32)]) -> String {
    gesture(engine, ToolType::Pen, points).render_items[0]
        .stroke_id
        .clone()
}

fn lasso_rect(engine: &mut WritingEngine, x0: f32, y0: f32, x1: f32, y1: f32) -> RenderPacket {
    gesture(
        engine,
        ToolType::Lasso,
        &[(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)],
    )
}

fn images(engine: &WritingEngine) -> Vec<ImageItem> {
    engine.document().get_page(PAGE).unwrap().images.clone()
}

fn image_ids(engine: &WritingEngine) -> Vec<String> {
    images(engine)
        .into_iter()
        .map(|image| image.image_id)
        .collect()
}

#[test]
fn add_image_then_undo_then_redo() {
    let mut engine = engine();
    let packet = engine.add_image(PAGE, image("image_1", 10.0, 20.0, 100.0, 50.0));
    let item = &packet.render_items[0];
    assert_eq!(item.stroke_id, "image_1");
    assert_eq!(item.layer, RenderLayerKind::Image);
    assert_eq!(item.text.as_deref(), Some("image_1_1.png"));
    assert!(item.render_points.is_empty());
    assert_eq!(
        (
            item.bounding_box.x,
            item.bounding_box.y,
            item.bounding_box.width,
            item.bounding_box.height
        ),
        (10.0, 20.0, 100.0, 50.0)
    );
    assert_eq!(packet.selected_stroke_ids, vec!["image_1".to_string()]);
    assert_eq!(image_ids(&engine), vec!["image_1"]);

    let undo = engine.undo();
    assert!(images(&engine).is_empty());
    assert_eq!(undo.deleted_stroke_ids, vec!["image_1".to_string()]);

    let redo = engine.redo();
    assert_eq!(image_ids(&engine), vec!["image_1"]);
    assert_eq!(redo.render_items[0].layer, RenderLayerKind::Image);
}

#[test]
fn document_without_images_round_trips_byte_identically() {
    let mut engine = engine();
    draw(&mut engine, &[(10.0, 10.0), (50.0, 50.0), (90.0, 20.0)]);
    let json = engine.save_document_json().unwrap();
    assert!(!json.contains("\"images\""));
    let reloaded = from_json(&json).unwrap();
    assert_eq!(
        writing_engine::storage::serializer::to_json(&reloaded).unwrap(),
        json
    );

    engine.add_image(PAGE, image("image_1", 1.0, 2.0, 3.0, 4.0));
    let json = engine.save_document_json().unwrap();
    let reloaded = from_json(&json).unwrap();
    assert_eq!(reloaded.get_page(PAGE).unwrap().images, images(&engine));
}

#[test]
fn lasso_around_image_selects_it() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 100.0, 100.0, 100.0, 100.0));
    engine.clear_selection(PAGE);
    let packet = lasso_rect(&mut engine, 50.0, 50.0, 250.0, 250.0);
    assert_eq!(packet.selected_stroke_ids, vec!["image_1".to_string()]);
}

#[test]
fn tap_on_image_with_no_ink_selects_topmost_image() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 100.0, 100.0, 100.0, 100.0));
    engine.add_image(PAGE, image("image_2", 150.0, 150.0, 100.0, 100.0));
    engine.clear_selection(PAGE);
    let packet = gesture(
        &mut engine,
        ToolType::Lasso,
        &[(160.0, 160.0), (161.0, 161.0)],
    );
    assert_eq!(packet.selected_stroke_ids, vec!["image_2".to_string()]);
}

#[test]
fn translate_and_scale_images_with_undo() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 100.0, 100.0, 100.0, 50.0));

    let packet = engine.translate_selection(PAGE, 10.0, 20.0, 5);
    let moved = &images(&engine)[0];
    assert_eq!((moved.x, moved.y), (110.0, 120.0));
    let item = &packet.render_items[0];
    assert_eq!(item.layer, RenderLayerKind::Image);
    assert_eq!((item.bounding_box.x, item.bounding_box.y), (110.0, 120.0));

    engine.scale_selection(PAGE, 110.0, 120.0, 2.0, 3.0, 6);
    let scaled = &images(&engine)[0];
    assert_eq!(
        (scaled.x, scaled.y, scaled.width, scaled.height),
        (110.0, 120.0, 200.0, 150.0)
    );

    engine.undo();
    let unscaled = &images(&engine)[0];
    assert_eq!(
        (unscaled.x, unscaled.y, unscaled.width, unscaled.height),
        (110.0, 120.0, 100.0, 50.0)
    );
    engine.undo();
    assert_eq!((images(&engine)[0].x, images(&engine)[0].y), (100.0, 100.0));
    engine.redo();
    assert_eq!((images(&engine)[0].x, images(&engine)[0].y), (110.0, 120.0));
}

#[test]
fn translate_moves_ink_and_image_in_one_undo_entry() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 100.0, 100.0, 100.0, 100.0));
    draw(
        &mut engine,
        &[(120.0, 120.0), (150.0, 150.0), (180.0, 130.0)],
    );
    lasso_rect(&mut engine, 50.0, 50.0, 250.0, 250.0);
    assert_eq!(
        engine
            .document()
            .get_page(PAGE)
            .unwrap()
            .selected_stroke_ids
            .len(),
        2
    );
    let before = engine.document().get_page(PAGE).unwrap().strokes[0].bounding_box;
    engine.translate_selection(PAGE, 5.0, 5.0, 9);
    engine.undo();
    assert_eq!(images(&engine)[0].x, 100.0);
    assert_eq!(
        engine.document().get_page(PAGE).unwrap().strokes[0].bounding_box,
        before
    );
}

#[test]
fn delete_selection_removes_images_and_undo_restores_order() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 0.0, 0.0, 10.0, 10.0));
    engine.add_image(PAGE, image("image_2", 100.0, 100.0, 10.0, 10.0));
    engine.add_image(PAGE, image("image_3", 200.0, 200.0, 10.0, 10.0));
    let stroke_id = draw(&mut engine, &[(90.0, 90.0), (110.0, 120.0), (130.0, 90.0)]);
    lasso_rect(&mut engine, 50.0, 50.0, 150.0, 150.0);

    let packet = engine.delete_selection(PAGE, 10);
    assert!(packet.deleted_stroke_ids.contains(&"image_2".to_string()));
    assert!(packet.deleted_stroke_ids.contains(&stroke_id));
    assert_eq!(image_ids(&engine), vec!["image_1", "image_3"]);
    assert!(engine.document().get_page(PAGE).unwrap().strokes.is_empty());

    engine.undo();
    assert_eq!(image_ids(&engine), vec!["image_1", "image_2", "image_3"]);
    assert_eq!(engine.document().get_page(PAGE).unwrap().strokes.len(), 1);
    engine.redo();
    assert_eq!(image_ids(&engine), vec!["image_1", "image_3"]);
}

#[test]
fn cut_leaves_images_in_place() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 100.0, 100.0, 100.0, 100.0));
    draw(
        &mut engine,
        &[(120.0, 120.0), (150.0, 150.0), (180.0, 130.0)],
    );
    lasso_rect(&mut engine, 50.0, 50.0, 250.0, 250.0);

    let (cut, packet) = engine.cut_selection(PAGE, 11);
    assert_eq!(cut.len(), 1);
    assert!(!packet.deleted_stroke_ids.contains(&"image_1".to_string()));
    assert_eq!(image_ids(&engine), vec!["image_1"]);
    assert!(engine.document().get_page(PAGE).unwrap().strokes.is_empty());
}

#[test]
fn rotate_clockwise_moves_image_and_swaps_size() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 10.0, 20.0, 100.0, 50.0));
    engine.rotate_page(PAGE, true).unwrap();
    let rotated = &images(&engine)[0];
    // (x, y, w, h) → (H − (y + h), x, h, w) with H = 1920.
    assert_eq!(
        (
            rotated.x,
            rotated.y,
            rotated.width,
            rotated.height,
            rotated.rotation
        ),
        (1850.0, 10.0, 50.0, 100.0, 90.0)
    );
    engine.undo();
    let restored = &images(&engine)[0];
    assert_eq!(
        (
            restored.x,
            restored.y,
            restored.width,
            restored.height,
            restored.rotation
        ),
        (10.0, 20.0, 100.0, 50.0, 0.0)
    );
}

#[test]
fn full_page_packets_list_image_items_first() {
    let mut engine = engine();
    draw(&mut engine, &[(10.0, 10.0), (50.0, 50.0), (90.0, 20.0)]);
    engine.add_image(PAGE, image("image_1", 1.0, 2.0, 3.0, 4.0));
    for packet in [
        engine.render_page(PAGE),
        engine.render_current_page(),
        engine.set_current_page(PAGE),
    ] {
        assert!(packet.full_redraw);
        let layers: Vec<_> = packet
            .render_items
            .iter()
            .map(|item| item.layer.clone())
            .collect();
        assert_eq!(
            layers,
            vec![RenderLayerKind::Image, RenderLayerKind::Writing]
        );
    }
}

#[test]
fn eraser_does_not_touch_images() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 100.0, 100.0, 100.0, 100.0));
    gesture(
        &mut engine,
        ToolType::Eraser,
        &[(90.0, 150.0), (150.0, 150.0), (210.0, 150.0)],
    );
    assert_eq!(image_ids(&engine), vec!["image_1"]);
}

#[test]
fn add_image_clamps_and_rejects_bad_input() {
    let mut engine = engine();
    let mut bad = image("image_nan", f32::NAN, 5.0, f32::NAN, 10.0);
    let packet = engine.add_image(PAGE, bad.clone());
    assert!(packet.render_items.is_empty());
    assert!(images(&engine).is_empty());
    assert!(!engine.can_undo());

    bad.width = f32::INFINITY;
    engine.add_image(PAGE, bad.clone());
    bad.width = -3.0;
    engine.add_image(PAGE, bad.clone());
    assert!(images(&engine).is_empty());

    let mut ok = image("image_ok", f32::NAN, 5.0, 10.0, 10.0);
    ok.rotation = f32::NAN;
    engine.add_image(PAGE, ok);
    let placed = &images(&engine)[0];
    assert_eq!((placed.x, placed.rotation), (0.0, 0.0));

    let mut turned = image("image_turned", 0.0, 0.0, 10.0, 10.0);
    turned.rotation = -95.0;
    engine.add_image(PAGE, turned);
    assert_eq!(images(&engine)[1].rotation, 270.0);
}

#[test]
fn add_image_rejects_duplicate_id() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 0.0, 0.0, 10.0, 10.0));
    let packet = engine.add_image(PAGE, image("image_1", 50.0, 50.0, 10.0, 10.0));
    assert!(packet.render_items.is_empty());
    assert_eq!(images(&engine).len(), 1);
    engine.undo();
    assert!(images(&engine).is_empty());
    assert!(!engine.can_undo());
}

#[test]
fn duplicate_page_remints_image_ids() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 0.0, 0.0, 10.0, 10.0));
    engine.duplicate_page(PAGE, "page_002").unwrap();
    let copy = &engine.document().get_page("page_002").unwrap().images;
    assert_eq!(copy.len(), 1);
    assert_ne!(copy[0].image_id, "image_1");
    assert!(copy[0].image_id.starts_with("image_"));
    assert_eq!(copy[0].asset_id, "image_1_1.png");
}

#[test]
fn set_selection_color_leaves_images_untouched() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 0.0, 0.0, 10.0, 10.0));
    let before = images(&engine);
    let packet = engine.set_selection_color(PAGE, "#ff0000".to_string(), 7);
    assert!(packet.render_items.is_empty());
    assert_eq!(images(&engine), before);
    engine.undo();
    assert!(images(&engine).is_empty(), "no colour entry was recorded");
}

#[test]
fn image_layer_bincode_index_is_pinned_at_8() {
    let bytes = bincode::serialize(&RenderLayerKind::Image).unwrap();
    assert_eq!(bytes, 8u32.to_le_bytes());
}

#[test]
fn select_items_selects_an_image_by_id_and_drops_unknown_ids() {
    let mut engine = engine();
    engine.add_image(PAGE, image("image_1", 10.0, 20.0, 100.0, 50.0));
    let packet = engine.select_items(PAGE, &["image_1".to_string(), "ghost".to_string()]);
    assert_eq!(packet.selected_stroke_ids, vec!["image_1".to_string()]);
    // Selection is a host-driven state change, so the next translate moves the image.
    let moved = engine.translate_selection(PAGE, 5.0, -5.0, 1);
    let item = moved
        .render_items
        .iter()
        .find(|item| item.stroke_id == "image_1")
        .expect("moved image is re-emitted");
    assert_eq!((item.bounding_box.x, item.bounding_box.y), (15.0, 15.0));
    let cleared = engine.select_items(PAGE, &[]);
    assert!(cleared.selected_stroke_ids.is_empty());
}

/// Oracle: locks in the exact `RenderPacket` (and undo) that selection
/// transforms produce today, composed from the same public API the old
/// `update_selected_strokes` uses, so the Task 5 refactor can't drift.
#[test]
fn selection_transform_packets_are_unchanged() {
    fn setup() -> WritingEngine {
        let mut engine = engine();
        engine.add_image(PAGE, image("image_1", 100.0, 100.0, 50.0, 50.0));
        draw(&mut engine, &[(10.0, 10.0), (30.0, 30.0), (50.0, 10.0)]);
        draw(&mut engine, &[(60.0, 60.0), (80.0, 80.0), (100.0, 60.0)]);
        lasso_rect(&mut engine, 0.0, 0.0, 200.0, 200.0);
        assert_eq!(
            engine
                .document()
                .get_page(PAGE)
                .unwrap()
                .selected_stroke_ids
                .len(),
            3
        );
        engine
    }

    // translate_selection: strokes + image all move.
    {
        let mut engine = setup();
        let page_before = engine.document().get_page(PAGE).unwrap().clone();
        let selected_ids = page_before.selected_stroke_ids.clone();
        let image_before = page_before.images[0].clone();

        let packet = engine.translate_selection(PAGE, 5.0, -3.0, 42);

        let page_after = engine.document().get_page(PAGE).unwrap().clone();
        let strokes_after = page_after.strokes.clone();
        let image_after = page_after.images[0].clone();

        let mut dirty_rects = Vec::new();
        for (before, after) in page_before.strokes.iter().zip(strokes_after.iter()) {
            dirty_rects.push(before.bounding_box);
            dirty_rects.push(after.bounding_box);
        }
        dirty_rects.push(image_before.bounds());

        let mut expected = RenderPacket::updates(
            PAGE.to_string(),
            &strokes_after.iter().collect::<Vec<&Stroke>>(),
            dirty_rects,
            selected_ids,
            packet.revision,
        );
        let images_packet =
            RenderPacket::from_images(PAGE, std::slice::from_ref(&image_after), packet.revision);
        expected.render_items.splice(0..0, images_packet.render_items);
        expected.dirty_regions.extend(images_packet.dirty_regions);

        assert_eq!(packet, expected);

        engine.undo();
        assert_eq!(engine.document().get_page(PAGE).unwrap(), &page_before);
    }

    // scale_selection: strokes + image all resize.
    {
        let mut engine = setup();
        let page_before = engine.document().get_page(PAGE).unwrap().clone();
        let selected_ids = page_before.selected_stroke_ids.clone();
        let image_before = page_before.images[0].clone();

        let packet = engine.scale_selection(PAGE, 0.0, 0.0, 2.0, 1.5, 42);

        let page_after = engine.document().get_page(PAGE).unwrap().clone();
        let strokes_after = page_after.strokes.clone();
        let image_after = page_after.images[0].clone();

        let mut dirty_rects = Vec::new();
        for (before, after) in page_before.strokes.iter().zip(strokes_after.iter()) {
            dirty_rects.push(before.bounding_box);
            dirty_rects.push(after.bounding_box);
        }
        dirty_rects.push(image_before.bounds());

        let mut expected = RenderPacket::updates(
            PAGE.to_string(),
            &strokes_after.iter().collect::<Vec<&Stroke>>(),
            dirty_rects,
            selected_ids,
            packet.revision,
        );
        let images_packet =
            RenderPacket::from_images(PAGE, std::slice::from_ref(&image_after), packet.revision);
        expected.render_items.splice(0..0, images_packet.render_items);
        expected.dirty_regions.extend(images_packet.dirty_regions);

        assert_eq!(packet, expected);

        engine.undo();
        assert_eq!(engine.document().get_page(PAGE).unwrap(), &page_before);
    }

    // set_selection_color: strokes only, image untouched → no image items.
    {
        let mut engine = setup();
        let page_before = engine.document().get_page(PAGE).unwrap().clone();
        let selected_ids = page_before.selected_stroke_ids.clone();

        let packet = engine.set_selection_color(PAGE, "#ff0000".to_string(), 42);

        let page_after = engine.document().get_page(PAGE).unwrap().clone();
        let strokes_after = page_after.strokes.clone();

        let mut dirty_rects = Vec::new();
        for (before, after) in page_before.strokes.iter().zip(strokes_after.iter()) {
            dirty_rects.push(before.bounding_box);
            dirty_rects.push(after.bounding_box);
        }

        let expected = RenderPacket::updates(
            PAGE.to_string(),
            &strokes_after.iter().collect::<Vec<&Stroke>>(),
            dirty_rects,
            selected_ids,
            packet.revision,
        );

        assert_eq!(packet, expected);

        engine.undo();
        assert_eq!(engine.document().get_page(PAGE).unwrap(), &page_before);
    }
}

#[test]
fn saved_document_json_is_compact() {
    let mut engine = engine();
    draw(&mut engine, &[(10.0, 10.0), (50.0, 50.0), (90.0, 20.0)]);
    let json = engine.save_document_json().unwrap();
    // Compact serde_json: no pretty-print newlines or "key": value spacing.
    assert!(!json.contains('\n'), "document JSON must be compact");
    assert!(!json.contains("\": "), "document JSON must be compact");
    let reloaded = from_json(&json).unwrap();
    assert_eq!(writing_engine::storage::serializer::to_json(&reloaded).unwrap(), json);
}
