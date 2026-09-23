//! Image placement on a page. Split out of tool_selection.rs.
use super::WritingEngine;
use crate::geometry::{clamp_coordinate, clamp_dimension};
use crate::history::command::Command;
use crate::render::render_packet::RenderPacket;
use crate::storage::page_data::ImageItem;

impl WritingEngine {
    /// Places an image on top of the page's other images (still below all ink)
    /// and selects it, as one undo entry.
    /// The placement arrives over IPC as host floats, so it is clamped like a
    /// stroke's; a non-positive size or an id already on the page is rejected
    /// (empty packet, no history).
    pub fn add_image(&mut self, page_id: &str, mut image: ImageItem) -> RenderPacket {
        image.x = clamp_coordinate(image.x);
        image.y = clamp_coordinate(image.y);
        image.width = clamp_dimension(image.width, 0.0);
        image.height = clamp_dimension(image.height, 0.0);
        image.rotation = if image.rotation.is_finite() {
            ((image.rotation / 90.0).round() * 90.0).rem_euclid(360.0)
        } else {
            0.0
        };
        let Some(page) = self.current_document.get_page_mut(page_id) else {
            return self.empty_packet(page_id.to_string());
        };
        if image.width <= 0.0
            || image.height <= 0.0
            || page.images.iter().any(|existing| existing.image_id == image.image_id)
        {
            return self.empty_packet(page_id.to_string());
        }
        page.images.push(image.clone());
        page.selected_stroke_ids = vec![image.image_id.clone()];
        let mut packet = RenderPacket::from_images(
            page_id.to_string(),
            std::slice::from_ref(&image),
            self.bump_revision(),
        );
        packet.selected_stroke_ids = vec![image.image_id.clone()];
        self.undo_redo_manager.record(Command::AddImage {
            page_id: page_id.to_string(),
            image,
        });
        packet
    }
}
