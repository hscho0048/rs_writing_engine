use super::WritingEngine;
use crate::history::command::Command;
use crate::render::render_packet::RenderPacket;
use crate::storage::page_data::ImageItem;
use crate::stroke::stroke::Stroke;

impl WritingEngine {
    /// Applies `update` to the selected strokes and `update_image` to the
    /// selected images, recording every change as ONE undo entry.
    pub(super) fn update_selected_strokes<F, G>(
        &mut self,
        page_id: &str,
        timestamp: u64,
        mut update: F,
        mut update_image: G,
    ) -> RenderPacket
    where
        F: FnMut(&mut Stroke),
        G: FnMut(&mut ImageItem),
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
        let mut image_updates = Vec::new();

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
            for image in &mut page.images {
                if !selected_stroke_ids.contains(&image.image_id) {
                    continue;
                }
                let before = image.clone();
                update_image(image);
                if *image == before {
                    continue;
                }
                dirty_rects.push(before.bounds());
                image_updates.push((before, image.clone()));
            }
        }

        if updates.is_empty() && image_updates.is_empty() {
            return self.selection_packet_for_page(page_id);
        }

        let updated_strokes: Vec<Stroke> = updates.iter().map(|(_, after)| after.clone()).collect();
        let updated_images: Vec<ImageItem> = image_updates
            .iter()
            .map(|(_, after)| after.clone())
            .collect();

        let mut commands: Vec<Command> = updates
            .into_iter()
            .map(|(before, after)| Command::UpdateStroke {
                page_id: page_id.to_string(),
                before,
                after,
            })
            .chain(
                image_updates
                    .into_iter()
                    .map(|(before, after)| Command::UpdateImage {
                        page_id: page_id.to_string(),
                        before,
                        after,
                    }),
            )
            .collect();
        let command = if commands.len() == 1 {
            commands.remove(0)
        } else {
            Command::Batch { commands }
        };
        self.undo_redo_manager.record(command.clone());

        let mut packet = RenderPacket::updates(
            page_id.to_string(),
            &updated_strokes,
            dirty_rects,
            selected_stroke_ids,
            self.bump_revision(),
        );
        let images = RenderPacket::from_images(page_id, &updated_images, packet.revision);
        packet.render_items.splice(0..0, images.render_items);
        packet.dirty_regions.extend(images.dirty_regions);
        packet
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
