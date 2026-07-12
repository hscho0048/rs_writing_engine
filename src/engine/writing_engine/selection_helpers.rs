use super::WritingEngine;
use crate::history::command::Command;
use crate::render::render_packet::RenderPacket;
use crate::stroke::stroke::Stroke;

impl WritingEngine {
    pub(super) fn update_selected_strokes<F>(
        &mut self,
        page_id: &str,
        timestamp: u64,
        mut update: F,
    ) -> RenderPacket
    where
        F: FnMut(&mut Stroke),
    {
        let Some(selected_stroke_ids) = self
            .current_document
            .get_page(page_id)
            .map(|page| page.selected_stroke_ids.clone())
        else {
            return self.empty_packet(page_id.to_string());
        };

        if selected_stroke_ids.is_empty() {
            return self.selection_packet_for_page(page_id);
        }

        let mut dirty_rects = Vec::new();
        let mut updates = Vec::new();

        if let Some(page) = self.current_document.get_page_mut(page_id) {
            for stroke in &mut page.strokes {
                if !selected_stroke_ids
                    .iter()
                    .any(|stroke_id| stroke_id == &stroke.stroke_id)
                {
                    continue;
                }

                let before = stroke.clone();
                update(stroke);
                stroke.updated_at = timestamp;
                if *stroke == before {
                    continue;
                }

                dirty_rects.push(before.bounding_box);
                dirty_rects.push(stroke.bounding_box);
                updates.push((before, stroke.clone()));
            }
        }

        if updates.is_empty() {
            return self.selection_packet_for_page(page_id);
        }

        let updated_strokes: Vec<Stroke> = updates.iter().map(|(_, after)| after.clone()).collect();

        self.render_cache.upsert_strokes(&updated_strokes);

        let mut commands: Vec<Command> = updates
            .into_iter()
            .map(|(before, after)| Command::UpdateStroke {
                page_id: page_id.to_string(),
                before,
                after,
            })
            .collect();
        let command = if commands.len() == 1 {
            commands.remove(0)
        } else {
            Command::Batch { commands }
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, timestamp);

        RenderPacket::updates(
            page_id.to_string(),
            &updated_strokes,
            dirty_rects,
            selected_stroke_ids,
            self.bump_revision(),
        )
    }

    pub(super) fn selection_packet_for_page(&mut self, page_id: &str) -> RenderPacket {
        let selected_stroke_ids = self
            .current_document
            .get_page(page_id)
            .map(|page| page.selected_stroke_ids.clone())
            .unwrap_or_default();
        RenderPacket::selection(
            page_id.to_string(),
            selected_stroke_ids,
            Vec::new(),
            self.bump_revision(),
        )
    }
}
