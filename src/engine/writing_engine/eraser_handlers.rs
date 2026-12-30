use super::WritingEngine;
use crate::eraser::eraser_engine::EraserEngine;
use crate::eraser::hit_test::sample_eraser_path;
use crate::eraser::stroke_splitter::split_stroke_at_eraser_contacts;
use crate::geometry::{Point, Rect};
use crate::history::command::Command;
use crate::input::input_event::{EraserMode, InputEvent, InputEventType};
use crate::render::render_item::RenderItem;
use crate::render::dirty_region::DirtyRegion;
use crate::render::render_packet::RenderPacket;
use crate::stroke::stroke::Stroke;
use crate::stroke::stroke_builder::StrokeBuilder;
use crate::tool::tool_type::ToolType;

/// The thinnest eraser. Mirrors the frontend's `WIDTH_RANGE.eraser`.
const MIN_ERASER_WIDTH: f32 = 1.0;

/// Most strokes a pen-up sends again to put them in order.
const MAX_REORDERED_STROKES: usize = 64;

/// Whether swapping the two would change what is seen: they overlap, differ in
/// colour (the same colour blends the same either way) and share a layer
/// (highlighter is drawn under all ink).
fn order_shows(a: &Stroke, b: &Stroke) -> bool {
    let highlight = |s: &Stroke| matches!(s.tool_type, ToolType::Highlighter) || s.style.is_highlighter;
    highlight(a) == highlight(b)
        && !a.style.color.eq_ignore_ascii_case(&b.style.color)
        && a.bounding_box.intersects(&b.bounding_box)
}

impl WritingEngine {
    pub(super) fn eraser_centers_for_event(
        &mut self,
        event: &InputEvent,
        page_point: Point,
        radius: f32,
    ) -> Vec<Point> {
        match &event.event_type {
            InputEventType::PointerDown => {
                self.active_eraser_positions
                    .insert(event.pointer_id, page_point);
                vec![page_point]
            }
            InputEventType::PointerMove | InputEventType::PointerUp => {
                let centers = if let Some(previous) =
                    self.active_eraser_positions.get(&event.pointer_id).copied()
                {
                    sample_eraser_path(previous, page_point, radius)
                } else {
                    vec![page_point]
                };

                if matches!(&event.event_type, InputEventType::PointerUp) {
                    self.active_eraser_positions.remove(&event.pointer_id);
                } else {
                    self.active_eraser_positions
                        .insert(event.pointer_id, page_point);
                }
                centers
            }
            _ => Vec::new(),
        }
    }

    /// The pieces of a cut stroke sit where it was, but the packets of the drag
    /// could only append them. At pen-up, name the strokes that are now in the
    /// wrong order in `discarded_stroke_ids` and send them again, in page order
    /// (the host drops first, then appends). Not the whole page: the native
    /// overlay's packet is JSON, and a full page stalls the UI on every erase.
    pub(super) fn restore_cut_order(&self, packet: &mut RenderPacket) {
        let sent: std::collections::HashMap<&str, usize> = self
            .undo_redo_manager
            .gesture_pieces()
            .enumerate()
            .map(|(order, id)| (id, order))
            .collect();
        if sent.is_empty() {
            return;
        }
        let Some(page) = self.current_document.get_page(&self.current_page_id) else {
            return;
        };

        // Walking the page bottom up: the pieces and moved strokes passed so
        // far, each with its place among the sent pieces (None once it moves).
        let mut above: Vec<(&Stroke, Option<usize>)> = Vec::new();
        let mut moved: Vec<&Stroke> = Vec::new();
        for stroke in &page.strokes {
            let order = sent.get(stroke.stroke_id.as_str()).copied();
            // Wrong if something under `stroke` on the page is over it on screen:
            // any piece or moved stroke, for a stroke that is not a piece.
            let wrong = above.iter().any(|&(under, place)| {
                order_shows(under, stroke)
                    && order.is_none_or(|own| place.is_none_or(|place| place > own))
            });
            if wrong {
                moved.push(stroke);
                above.push((stroke, None));
            } else if order.is_some() {
                above.push((stroke, order));
            }
            // ponytail: a cap, so one lift never costs a page. Past it the
            // overlap stays wrong until the page is loaded again.
            if moved.len() > MAX_REORDERED_STROKES {
                return;
            }
        }
        if moved.is_empty() {
            return;
        }

        let ids: std::collections::HashSet<&str> =
            moved.iter().map(|stroke| stroke.stroke_id.as_str()).collect();
        packet
            .render_items
            .retain(|item| !ids.contains(item.stroke_id.as_str()));
        for stroke in moved {
            packet.discarded_stroke_ids.push(stroke.stroke_id.clone());
            packet.dirty_regions.push(DirtyRegion::new(stroke.bounding_box));
            packet.render_items.push(RenderItem::from_stroke(stroke, false));
        }
    }

    pub(super) fn handle_eraser_event(&mut self, event: InputEvent) -> RenderPacket {
        if !matches!(
            &event.event_type,
            InputEventType::PointerDown | InputEventType::PointerMove | InputEventType::PointerUp
        ) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let eraser = EraserEngine {
            radius: self.current_style.width.max(MIN_ERASER_WIDTH) / 2.0,
        };
        let eraser_centers = self.eraser_centers_for_event(&event, page_point, eraser.radius);
        if eraser_centers.is_empty() {
            return self.empty_event_packet(&event);
        }
        let Some(page) = self.current_document.get_page(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        // Indices, not clones: most hits on a drag are strokes the eraser only
        // grazes, and only the ones that actually split need an owned copy
        // (for undo). The page is not touched until every split is known, so
        // the indices stay valid for the replacement below.
        let hit_indices = eraser.hit_indices_along_path(page, &eraser_centers);
        if hit_indices.is_empty() {
            return self.empty_event_packet(&event);
        }

        if matches!(event.eraser_mode, EraserMode::Stroke) {
            return self.handle_stroke_eraser_event(event, hit_indices);
        }

        let mut deleted_ids = Vec::new();
        let mut dirty_rects = Vec::new();
        let mut page_replacements = Vec::new();
        let mut commands = Vec::new();
        // Same running shift `replace_strokes_at` applies.
        let mut shift = 0isize;

        for index in hit_indices {
            let original = &page.strokes[index];
            let Some(replacements) =
                split_stroke_at_eraser_contacts(original, &eraser_centers, eraser.radius)
            else {
                continue;
            };
            deleted_ids.push(original.stroke_id.clone());
            dirty_rects.push(original.bounding_box);
            page_replacements.push((index, replacements.clone()));
            let landing_index = Some((index as isize + shift) as usize);
            shift += replacements.len() as isize - 1;
            commands.push(Command::ReplaceStroke {
                page_id: event.page_id.clone(),
                original: original.clone(),
                replacements,
                landing_index,
            });
        }

        if commands.is_empty() {
            return self.empty_event_packet(&event);
        }

        let Some(page_mut) = self.current_document.get_page_mut(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        let piece_indices = page_mut.replace_strokes_at(page_replacements);

        self.undo_redo_manager.record_gesture(commands);
        let revision = self.bump_revision();

        // Rendered from the page's own pieces, in the order they were split
        // (which is z-order), so the tessellation they fill stays in use.
        let Some(page) = self.current_document.get_page(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        RenderPacket::replacement(
            event.page_id.clone(),
            deleted_ids,
            piece_indices.iter().map(|&index| &page.strokes[index]),
            dirty_rects,
            revision,
        )
    }

    fn handle_stroke_eraser_event(
        &mut self,
        event: InputEvent,
        hit_indices: Vec<usize>,
    ) -> RenderPacket {
        let Some((deleted_ids, dirty_rects, command)) =
            self.delete_strokes(&event.page_id, hit_indices)
        else {
            return self.empty_event_packet(&event);
        };
        self.undo_redo_manager.record_gesture(vec![command]);

        RenderPacket::deletion(
            event.page_id,
            deleted_ids,
            dirty_rects,
            self.bump_revision(),
        )
    }

    /// Remove the strokes at `hit_indices` (ascending, straight from a hit
    /// query on this page) from `page_id` and return one `Command::DeleteStroke`
    /// covering all of them for the caller to record; the indices are what undo
    /// restores z-order from. The strokes are moved into the command, never
    /// cloned. Shared by the stroke eraser and scribble-to-erase
    /// (`erase_by_scribble`). `None` if the page doesn't exist.
    fn delete_strokes(
        &mut self,
        page_id: &str,
        hit_indices: Vec<usize>,
    ) -> Option<(Vec<String>, Vec<Rect>, Command)> {
        let page_mut = self.current_document.get_page_mut(page_id)?;
        let strokes = page_mut.remove_strokes_at(&hit_indices);
        let deleted_ids: Vec<String> = strokes
            .iter()
            .map(|stroke| stroke.stroke_id.clone())
            .collect();
        let dirty_rects: Vec<Rect> = strokes.iter().map(|stroke| stroke.bounding_box).collect();

        let command = Command::DeleteStroke {
            page_id: page_id.to_string(),
            strokes,
            indices: hit_indices,
        };

        Some((deleted_ids, dirty_rects, command))
    }

    /// PointerUp recognized the finished stroke as a scribble covering
    /// `targets` (already filtered by `eraser::scribble::scribble_targets`):
    /// delete them as a single undo step, same as the stroke eraser, and
    /// discard the scribble itself — via `builder.discarded_preview()` — so it
    /// never commits. See `handle_writing_event`'s PointerUp branch.
    pub(super) fn erase_by_scribble(
        &mut self,
        builder: StrokeBuilder,
        targets: Vec<usize>,
        event: &InputEvent,
    ) -> RenderPacket {
        let (_, scribble_id, scribble_bounds) = builder.discarded_preview();
        let page_id = event.page_id.clone();

        let Some((deleted_ids, mut dirty_rects, command)) =
            self.delete_strokes(&page_id, targets)
        else {
            return RenderPacket::discard(
                page_id,
                vec![scribble_id],
                vec![scribble_bounds],
                self.bump_revision(),
            );
        };
        self.undo_redo_manager.record(command);
        dirty_rects.push(scribble_bounds);

        let mut packet = RenderPacket::deletion(page_id, deleted_ids, dirty_rects, self.bump_revision());
        packet.discarded_stroke_ids = vec![scribble_id];
        packet
    }
}
