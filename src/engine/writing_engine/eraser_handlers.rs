use super::WritingEngine;
use crate::eraser::eraser_engine::EraserEngine;
use crate::eraser::hit_test::sample_eraser_path;
use crate::eraser::stroke_splitter::split_stroke_at_eraser_contacts;
use crate::geometry::{Point, Rect};
use crate::history::command::Command;
use crate::input::input_event::{EraserMode, InputEvent, InputEventType};
use crate::render::render_packet::RenderPacket;
use crate::stroke::stroke::Stroke;
use crate::stroke::stroke_builder::StrokeBuilder;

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

    pub(super) fn handle_eraser_event(&mut self, event: InputEvent) -> RenderPacket {
        if !matches!(
            &event.event_type,
            InputEventType::PointerDown | InputEventType::PointerMove | InputEventType::PointerUp
        ) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let eraser = EraserEngine {
            radius: (self.current_style.width.max(12.0)) / 2.0,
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
            let hit_strokes: Vec<Stroke> =
                hit_indices.iter().map(|&index| page.strokes[index].clone()).collect();
            return self.handle_stroke_eraser_event(event, hit_strokes);
        }

        let mut deleted_ids = Vec::new();
        let mut dirty_rects = Vec::new();
        let mut page_replacements = Vec::new();
        let mut commands = Vec::new();

        for index in hit_indices {
            let original = &page.strokes[index];
            let erase_radius = eraser.radius + original.style.width * 0.5;
            let Some(replacements) =
                split_stroke_at_eraser_contacts(original, &eraser_centers, erase_radius)
            else {
                continue;
            };
            deleted_ids.push(original.stroke_id.clone());
            dirty_rects.push(original.bounding_box);
            page_replacements.push((index, replacements.clone()));
            commands.push(Command::ReplaceStroke {
                page_id: event.page_id.clone(),
                original: original.clone(),
                replacements,
            });
        }

        if commands.is_empty() {
            return self.empty_event_packet(&event);
        }

        let Some(page_mut) = self.current_document.get_page_mut(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        let piece_indices = page_mut.replace_strokes_at(page_replacements);

        let command = if commands.len() == 1 {
            commands.remove(0)
        } else {
            Command::Batch { commands }
        };
        self.undo_redo_manager.record(command);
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
        hit_strokes: Vec<Stroke>,
    ) -> RenderPacket {
        if hit_strokes.is_empty() {
            return self.empty_event_packet(&event);
        }
        let Some((deleted_ids, dirty_rects)) =
            self.delete_strokes_and_record(&event.page_id, hit_strokes)
        else {
            return self.empty_event_packet(&event);
        };

        RenderPacket::deletion(
            event.page_id,
            deleted_ids,
            dirty_rects,
            self.bump_revision(),
        )
    }

    /// Remove `hit_strokes` from `page_id` and record one `Command::DeleteStroke`
    /// undo entry covering all of them (z-order preserved via each stroke's
    /// index before removal). Shared by the stroke eraser and scribble-to-erase
    /// (`erase_by_scribble`), which both delete a batch of strokes as a single
    /// undo step. `None` if the page doesn't exist.
    fn delete_strokes_and_record(
        &mut self,
        page_id: &str,
        hit_strokes: Vec<Stroke>,
    ) -> Option<(Vec<String>, Vec<Rect>)> {
        let deleted_ids: Vec<String> = hit_strokes
            .iter()
            .map(|stroke| stroke.stroke_id.clone())
            .collect();
        let dirty_rects: Vec<Rect> = hit_strokes
            .iter()
            .map(|stroke| stroke.bounding_box)
            .collect();

        let page_mut = self.current_document.get_page_mut(page_id)?;
        // Record each stroke's current index before removal so undo can restore z-order.
        let indices: Vec<usize> = deleted_ids
            .iter()
            .map(|id| {
                page_mut
                    .strokes
                    .iter()
                    .position(|stroke| &stroke.stroke_id == id)
                    .unwrap_or(usize::MAX)
            })
            .collect();
        page_mut.remove_strokes_by_ids(&deleted_ids);

        let command = Command::DeleteStroke {
            page_id: page_id.to_string(),
            strokes: hit_strokes,
            indices,
        };
        self.undo_redo_manager.record(command);

        Some((deleted_ids, dirty_rects))
    }

    /// PointerUp recognized the finished stroke as a scribble covering
    /// `targets` (already filtered by `eraser::scribble::scribble_targets`):
    /// delete them as a single undo step, same as the stroke eraser, and
    /// discard the scribble itself — via `builder.discarded_preview()` — so it
    /// never commits. See `handle_writing_event`'s PointerUp branch.
    pub(super) fn erase_by_scribble(
        &mut self,
        builder: StrokeBuilder,
        targets: Vec<Stroke>,
        event: &InputEvent,
    ) -> RenderPacket {
        let (_, scribble_id, scribble_bounds) = builder.discarded_preview();
        let page_id = event.page_id.clone();

        let Some((deleted_ids, mut dirty_rects)) =
            self.delete_strokes_and_record(&page_id, targets)
        else {
            return RenderPacket::discard(
                page_id,
                vec![scribble_id],
                vec![scribble_bounds],
                self.bump_revision(),
            );
        };
        dirty_rects.push(scribble_bounds);

        let mut packet = RenderPacket::deletion(page_id, deleted_ids, dirty_rects, self.bump_revision());
        packet.discarded_stroke_ids = vec![scribble_id];
        packet
    }
}
