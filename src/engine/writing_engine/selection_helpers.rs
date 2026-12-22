use super::WritingEngine;
use crate::history::command::Command;
use crate::render::dirty_region::DirtyRegion;
use crate::render::render_item::RenderItem;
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
        transform: Option<&'static str>,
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
        let mut changed_stroke_ids = Vec::new();
        let mut changed_image_ids = Vec::new();
        let mut commands: Vec<Command> = Vec::new();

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
                changed_stroke_ids.push(stroke.stroke_id.clone());
                commands.push(Command::UpdateStroke {
                    page_id: page_id.to_string(),
                    before,
                    after: stroke.clone(),
                });
            }
            // The strokes were edited in place, so the grid still holds their
            // old bounds: without this the eraser and lasso looked for a moved
            // stroke where it used to be.
            if !changed_stroke_ids.is_empty() {
                page.invalidate_spatial_index();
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
                changed_image_ids.push(image.image_id.clone());
                commands.push(Command::UpdateImage {
                    page_id: page_id.to_string(),
                    before,
                    after: image.clone(),
                });
            }
        }

        if commands.is_empty() {
            return self.selection_packet_for_page(page_id);
        }

        match transform {
            Some(kind) => self.undo_redo_manager.record_transform(commands, timestamp, kind),
            None => self.undo_redo_manager.record_all(commands),
        }

        let revision = self.bump_revision();
        let page = self
            .current_document
            .get_page(page_id)
            .expect("page existed above");

        let changed_strokes: Vec<&Stroke> = page
            .strokes
            .iter()
            .filter(|stroke| changed_stroke_ids.contains(&stroke.stroke_id))
            .collect();
        let mut packet = RenderPacket::updates(
            page_id.to_string(),
            &changed_strokes,
            dirty_rects,
            selected_stroke_ids,
            revision,
        );

        let image_items = page
            .images
            .iter()
            .filter(|image| changed_image_ids.contains(&image.image_id));
        let mut image_render_items = Vec::new();
        let mut image_dirty_regions = Vec::new();
        for image in image_items {
            image_render_items.push(RenderItem::from_image(image));
            image_dirty_regions.push(DirtyRegion::new(image.bounds()));
        }
        packet.render_items.splice(0..0, image_render_items);
        packet.dirty_regions.extend(image_dirty_regions);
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
