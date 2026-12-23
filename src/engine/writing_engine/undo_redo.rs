use super::WritingEngine;
use crate::geometry::Rect;
use crate::history::command::Command;
use crate::render::dirty_region::DirtyRegion;
use crate::render::render_packet::RenderPacket;
use crate::storage::page_data::ImageItem;
use crate::stroke::stroke::Stroke;

impl WritingEngine {
    pub(super) fn apply_undo(&mut self, command: &Command) -> RenderPacket {
        match command {
            Command::Batch { commands } => {
                let mut packet = self.empty_current_page_packet();
                for command in commands.iter().rev() {
                    let next_packet = self.apply_undo(command);
                    packet.merge(next_packet);
                }
                packet
            }
            Command::AddStroke { page_id, stroke } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.remove_stroke(&stroke.stroke_id);
                    page.selected_stroke_ids
                        .retain(|stroke_id| stroke_id != &stroke.stroke_id);
                }
                RenderPacket::deletion(
                    page_id.clone(),
                    vec![stroke.stroke_id.clone()],
                    vec![stroke.bounding_box],
                    self.bump_revision(),
                )
            }
            Command::DeleteStroke {
                page_id,
                strokes,
                indices,
            } => self.restore_deleted_strokes(page_id, strokes, indices),
            Command::ReplaceStroke {
                page_id,
                original,
                replacements,
                landing_index,
            } => self.undo_stroke_replacement(page_id, original, replacements, *landing_index),
            Command::UpdateStroke {
                page_id,
                before,
                after,
            } => self.swap_updated_stroke(page_id, after, before),
            // Undo a reorder by putting the page back in its original slot among
            // ALL pages: a visible index cannot say which side of a soft-deleted
            // page it was on. Content rides on the PageData, so only order changes;
            // stamp the packet with the moved page's id so the frontend follows it.
            Command::ReorderPage {
                page_id,
                from_index,
                from_position,
                ..
            } => {
                let pages = &mut self.current_document.pages;
                match (pages.iter().position(|page| &page.page_id == page_id), from_position) {
                    (Some(current), Some(position)) => {
                        let page = pages.remove(current);
                        pages.insert((*position).min(pages.len()), page);
                    }
                    _ => {
                        self.move_page(page_id, *from_index);
                    }
                }
                RenderPacket::empty(page_id.clone(), self.bump_revision())
            }
            Command::AddPage {
                page_id,
                previous_page_id,
                ..
            } => {
                let viewing_it = &self.current_page_id == page_id;
                self.remove_page_hard(page_id);
                if let Some(previous) = previous_page_id.as_deref().filter(|_| viewing_it) {
                    if self.current_document.get_page(previous).is_some() {
                        self.current_page_id = previous.to_string();
                    }
                }
                RenderPacket::empty(self.current_page_id.clone(), self.bump_revision())
            }
            Command::DeletePage { page_id } => {
                self.mark_page_restored(page_id);
                RenderPacket::empty(page_id.clone(), self.bump_revision())
            }
            Command::RotatePage {
                page_id,
                quarter_turns,
            } => {
                // `% 4` first: quarter_turns is u8, so an out-of-range value (or a
                // recorded 4) underflowed the subtraction. turn_page re-mods, so 4
                // means "no turn".
                self.turn_page(page_id, 4 - quarter_turns % 4);
                self.render_page(page_id)
            }
            Command::RestorePage { page_id } => self.delete_and_show_neighbour(page_id),
            Command::AddImage { page_id, image } => {
                self.remove_images(page_id, std::slice::from_ref(image))
            }
            Command::DeleteImages {
                page_id,
                images,
                indices,
            } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    let mut restorable: Vec<(usize, &ImageItem)> = indices
                        .iter()
                        .copied()
                        .chain(std::iter::repeat(usize::MAX))
                        .zip(images)
                        .collect();
                    restorable.sort_by_key(|(index, _)| *index);
                    for (index, image) in restorable {
                        let index = index.min(page.images.len());
                        page.images.insert(index, image.clone());
                    }
                }
                RenderPacket::from_images(page_id.clone(), images, self.bump_revision())
            }
            Command::UpdateImage {
                page_id, before, ..
            } => self.set_image(page_id, before),
        }
    }

    /// Undo/redo of a page delete: the packet names the page next to the one
    /// that went, so the editor stays there instead of going to wherever the
    /// pen last was.
    fn delete_and_show_neighbour(&mut self, page_id: &str) -> RenderPacket {
        self.mark_page_deleted(page_id);
        let position = self
            .current_document
            .pages
            .iter()
            .position(|page| page.page_id == page_id);
        if let Some(position) = position {
            self.settle_current_page_at(position);
        }
        RenderPacket::empty(self.current_page_id.clone(), self.bump_revision())
    }

    fn remove_images(&mut self, page_id: &str, images: &[ImageItem]) -> RenderPacket {
        let ids: Vec<String> = images.iter().map(|image| image.image_id.clone()).collect();
        if let Some(page) = self.current_document.get_page_mut(page_id) {
            page.remove_images_by_ids(&ids);
            page.selected_stroke_ids.retain(|id| !ids.contains(id));
        }
        let rects = images.iter().map(ImageItem::bounds).collect();
        RenderPacket::deletion(page_id.to_string(), ids, rects, self.bump_revision())
    }

    fn set_image(&mut self, page_id: &str, image: &ImageItem) -> RenderPacket {
        let mut dirty_rects = Vec::new();
        let mut selected_stroke_ids = Vec::new();
        if let Some(page) = self.current_document.get_page_mut(page_id) {
            if let Some(slot) = page
                .images
                .iter_mut()
                .find(|slot| slot.image_id == image.image_id)
            {
                dirty_rects.push(slot.bounds());
                *slot = image.clone();
            }
            selected_stroke_ids = page.selected_stroke_ids.clone();
        }
        let mut packet = RenderPacket::from_images(
            page_id.to_string(),
            std::slice::from_ref(image),
            self.bump_revision(),
        );
        packet
            .dirty_regions
            .extend(dirty_rects.into_iter().map(DirtyRegion::new));
        packet.selected_stroke_ids = selected_stroke_ids;
        packet
    }

    fn restore_deleted_strokes(
        &mut self,
        page_id: &str,
        strokes: &[Stroke],
        indices: &[usize],
    ) -> RenderPacket {
        if let Some(page) = self.current_document.get_page_mut(page_id) {
            let mut restorable: Vec<(usize, Stroke)> = strokes
                .iter()
                .enumerate()
                .map(|(index, stroke)| {
                    (
                        indices.get(index).copied().unwrap_or(usize::MAX),
                        stroke.clone(),
                    )
                })
                .collect();
            restorable.sort_by_key(|(index, _)| *index);
            for (index, stroke) in restorable {
                page.insert_stroke_at(index, stroke);
            }
        }
        RenderPacket::from_strokes(page_id.to_string(), strokes, false, self.bump_revision())
    }

    fn undo_stroke_replacement(
        &mut self,
        page_id: &str,
        original: &Stroke,
        replacements: &[Stroke],
        landing_index: Option<usize>,
    ) -> RenderPacket {
        let replacement_ids: Vec<String> = replacements
            .iter()
            .map(|stroke| stroke.stroke_id.clone())
            .collect();
        let mut dirty_rects: Vec<Rect> = replacements
            .iter()
            .map(|stroke| stroke.bounding_box)
            .collect();
        dirty_rects.push(original.bounding_box);
        if let Some(page) = self.current_document.get_page_mut(page_id) {
            let insert_at = landing_index.or_else(|| {
                page.strokes
                    .iter()
                    .position(|stroke| replacement_ids.contains(&stroke.stroke_id))
            });
            page.remove_strokes_by_ids(&replacement_ids);
            match insert_at {
                Some(index) => page.insert_stroke_at(index, original.clone()),
                None => page.add_stroke(original.clone()),
            }
        }
        RenderPacket::replacement(
            page_id.to_string(),
            replacement_ids,
            std::slice::from_ref(original),
            dirty_rects,
            self.bump_revision(),
        )
    }

    fn swap_updated_stroke(
        &mut self,
        page_id: &str,
        removed: &Stroke,
        replacement: &Stroke,
    ) -> RenderPacket {
        let selected_stroke_ids = if let Some(page) = self.current_document.get_page_mut(page_id) {
            page.replace_stroke(&removed.stroke_id, vec![replacement.clone()]);
            page.selected_stroke_ids.clone()
        } else {
            Vec::new()
        };
        RenderPacket::updates(
            page_id.to_string(),
            &[replacement],
            vec![removed.bounding_box, replacement.bounding_box],
            selected_stroke_ids,
            self.bump_revision(),
        )
    }

    pub(super) fn apply_redo(&mut self, command: &Command) -> RenderPacket {
        match command {
            Command::Batch { commands } => {
                let mut packet = self.empty_current_page_packet();
                for command in commands {
                    let next_packet = self.apply_redo(command);
                    packet.merge(next_packet);
                }
                packet
            }
            Command::AddStroke { page_id, stroke } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.add_stroke(stroke.clone());
                }
                RenderPacket::from_stroke(stroke, false, self.bump_revision())
            }
            Command::DeleteStroke {
                page_id, strokes, ..
            } => {
                let ids: Vec<String> = strokes
                    .iter()
                    .map(|stroke| stroke.stroke_id.clone())
                    .collect();
                let rects: Vec<Rect> = strokes.iter().map(|stroke| stroke.bounding_box).collect();
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.remove_strokes_by_ids(&ids);
                }
                RenderPacket::deletion(page_id.clone(), ids, rects, self.bump_revision())
            }
            Command::ReplaceStroke {
                page_id,
                original,
                replacements,
                ..
            } => {
                let mut dirty_rects = vec![original.bounding_box];
                dirty_rects.extend(replacements.iter().map(|stroke| stroke.bounding_box));
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.replace_stroke(&original.stroke_id, replacements.clone());
                }
                RenderPacket::replacement(
                    page_id.clone(),
                    vec![original.stroke_id.clone()],
                    replacements,
                    dirty_rects,
                    self.bump_revision(),
                )
            }
            Command::UpdateStroke {
                page_id,
                before,
                after,
            } => self.swap_updated_stroke(page_id, before, after),
            // Redo a reorder by moving the page to its recorded landed visible index.
            Command::ReorderPage {
                page_id, to_index, ..
            } => {
                self.move_page(page_id, *to_index);
                RenderPacket::empty(page_id.clone(), self.bump_revision())
            }
            Command::AddPage {
                page_id,
                visible_index,
                snapshot,
                ..
            } => {
                self.insert_snapshot(snapshot, *visible_index);
                self.current_page_id = page_id.clone();
                RenderPacket::empty(page_id.clone(), self.bump_revision())
            }
            Command::DeletePage { page_id } => self.delete_and_show_neighbour(page_id),
            Command::RotatePage {
                page_id,
                quarter_turns,
            } => {
                self.turn_page(page_id, *quarter_turns);
                self.render_page(page_id)
            }
            Command::RestorePage { page_id } => {
                self.mark_page_restored(page_id);
                RenderPacket::empty(page_id.clone(), self.bump_revision())
            }
            Command::AddImage { page_id, image } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.images.push(image.clone());
                }
                RenderPacket::from_images(
                    page_id.clone(),
                    std::slice::from_ref(image),
                    self.bump_revision(),
                )
            }
            Command::DeleteImages {
                page_id, images, ..
            } => self.remove_images(page_id, images),
            Command::UpdateImage { page_id, after, .. } => self.set_image(page_id, after),
        }
    }
}
