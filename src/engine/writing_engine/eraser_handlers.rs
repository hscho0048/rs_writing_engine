use super::WritingEngine;
use crate::eraser::eraser_engine::EraserEngine;
use crate::eraser::stroke_splitter::split_stroke_at_eraser_contacts;
use crate::geometry::{Point, Rect};
use crate::history::command::Command;
use crate::input::input_event::{EraserMode, InputEvent, InputEventType};
use crate::render::render_packet::RenderPacket;
use crate::stroke::stroke::Stroke;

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
        let hit_strokes: Vec<Stroke> = eraser
            .hit_strokes_along_path(page, &eraser_centers)
            .into_iter()
            .cloned()
            .collect();
        if hit_strokes.is_empty() {
            return self.empty_event_packet(&event);
        }

        if matches!(event.eraser_mode, EraserMode::Stroke) {
            return self.handle_stroke_eraser_event(event, hit_strokes);
        }

        let mut deleted_ids = Vec::new();
        let mut dirty_rects = Vec::new();
        let mut replacement_strokes = Vec::new();
        let mut commands = Vec::new();

        for original in hit_strokes {
            let erase_radius = eraser.radius + original.style.width * 0.5;
            let Some(replacements) =
                split_stroke_at_eraser_contacts(&original, &eraser_centers, erase_radius)
            else {
                continue;
            };
            deleted_ids.push(original.stroke_id.clone());
            dirty_rects.push(original.bounding_box);
            replacement_strokes.extend(replacements.clone());
            commands.push(Command::ReplaceStroke {
                page_id: event.page_id.clone(),
                original,
                replacements,
            });
        }

        if commands.is_empty() {
            return self.empty_event_packet(&event);
        }

        let Some(page_mut) = self.current_document.get_page_mut(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        for command in &commands {
            if let Command::ReplaceStroke {
                original,
                replacements,
                ..
            } = command
            {
                page_mut.replace_stroke(&original.stroke_id, replacements.clone());
                self.render_cache.remove(&original.stroke_id);
                self.render_cache.upsert_strokes(replacements);
            }
        }

        let command = if commands.len() == 1 {
            commands.remove(0)
        } else {
            Command::Batch { commands }
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, event.timestamp);

        RenderPacket::replacement(
            event.page_id,
            deleted_ids,
            &replacement_strokes,
            dirty_rects,
            self.bump_revision(),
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

        let deleted_ids: Vec<String> = hit_strokes
            .iter()
            .map(|stroke| stroke.stroke_id.clone())
            .collect();
        let dirty_rects: Vec<Rect> = hit_strokes
            .iter()
            .map(|stroke| stroke.bounding_box)
            .collect();

        let Some(page_mut) = self.current_document.get_page_mut(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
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
        self.render_cache.remove_strokes(&deleted_ids);

        let command = Command::DeleteStroke {
            page_id: event.page_id.clone(),
            strokes: hit_strokes,
            indices,
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, event.timestamp);

        RenderPacket::deletion(
            event.page_id,
            deleted_ids,
            dirty_rects,
            self.bump_revision(),
        )
    }
}

fn sample_eraser_path(start: Point, end: Point, radius: f32) -> Vec<Point> {
    let distance = start.distance_to(end);
    if !distance.is_finite() || distance <= f32::EPSILON {
        return vec![end];
    }

    let step = (radius * 0.6).max(2.0);
    // Clamp the sample count so degenerate/garbage coordinates (huge distance or
    // tiny scale) can't drive an unbounded allocation.
    let steps = ((distance / step).ceil().max(1.0) as usize).min(4096);
    (1..=steps)
        .map(|index| {
            let t = index as f32 / steps as f32;
            Point::new(
                start.x + (end.x - start.x) * t,
                start.y + (end.y - start.y) * t,
            )
        })
        .collect()
}
