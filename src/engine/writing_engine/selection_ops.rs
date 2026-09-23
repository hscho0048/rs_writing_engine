//! Selection transforms, colour, select/clear, copy/cut/delete and paste. Split out of
//! tool_selection.rs.
use super::WritingEngine;
use crate::geometry::{clamp_coordinate, Point, Rect};
use crate::history::command::Command;
use crate::render::render_packet::RenderPacket;
use crate::selection::selection_transform::{scale_stroke, translate_stroke};
use crate::stroke::stroke::{next_stroke_id, Stroke};

impl WritingEngine {
    pub fn translate_selection(
        &mut self,
        page_id: &str,
        dx: f32,
        dy: f32,
        timestamp: u64,
    ) -> RenderPacket {
        if !dx.is_finite() || !dy.is_finite() || (dx.abs() < 0.01 && dy.abs() < 0.01) {
            return self.selection_packet_for_page(page_id);
        }

        self.update_selected_strokes(
            page_id,
            timestamp,
            |stroke| translate_stroke(stroke, dx, dy),
            |image| {
                image.x = clamp_coordinate(image.x + dx);
                image.y = clamp_coordinate(image.y + dy);
            },
        )
    }

    pub fn scale_selection(
        &mut self,
        page_id: &str,
        origin_x: f32,
        origin_y: f32,
        scale_x: f32,
        scale_y: f32,
        timestamp: u64,
    ) -> RenderPacket {
        if !origin_x.is_finite()
            || !origin_y.is_finite()
            || !scale_x.is_finite()
            || !scale_y.is_finite()
        {
            return self.selection_packet_for_page(page_id);
        }

        let scale_x = scale_x.clamp(0.05, 20.0);
        let scale_y = scale_y.clamp(0.05, 20.0);
        if (scale_x - 1.0).abs() < 0.001 && (scale_y - 1.0).abs() < 0.001 {
            return self.selection_packet_for_page(page_id);
        }

        let origin = Point::new(origin_x, origin_y);
        self.update_selected_strokes(
            page_id,
            timestamp,
            |stroke| scale_stroke(stroke, origin, scale_x, scale_y),
            |image| {
                image.x = clamp_coordinate(origin.x + (image.x - origin.x) * scale_x);
                image.y = clamp_coordinate(origin.y + (image.y - origin.y) * scale_y);
                image.width = clamp_coordinate(image.width * scale_x);
                image.height = clamp_coordinate(image.height * scale_y);
            },
        )
    }

    pub fn set_selection_color(
        &mut self,
        page_id: &str,
        color: String,
        timestamp: u64,
    ) -> RenderPacket {
        let color = color.trim().to_string();
        if color.is_empty() {
            return self.selection_packet_for_page(page_id);
        }

        self.update_selected_strokes(
            page_id,
            timestamp,
            |stroke| stroke.style.color = color.clone(),
            |_| {},
        )
    }

    /// Select exactly `ids` (strokes and/or images on the page; unknown ids are
    /// dropped). The host uses it for a direct tap/hold on an item, where no
    /// lasso is drawn. Not an undo entry — selection never is.
    pub fn select_items(&mut self, page_id: &str, ids: &[String]) -> RenderPacket {
        if let Some(page) = self.current_document.get_page_mut(page_id) {
            page.selected_stroke_ids = ids
                .iter()
                .filter(|id| {
                    page.strokes.iter().any(|stroke| &stroke.stroke_id == *id)
                        || page.images.iter().any(|image| &image.image_id == *id)
                })
                .cloned()
                .collect();
        }
        self.selection_packet_for_page(page_id)
    }

    pub fn clear_selection(&mut self, page_id: &str) -> RenderPacket {
        if let Some(page) = self.current_document.get_page_mut(page_id) {
            page.selected_stroke_ids.clear();
        }
        RenderPacket::selection(
            page_id.to_string(),
            Vec::new(),
            Vec::new(),
            self.bump_revision(),
        )
    }

    pub fn copy_selection(&self, page_id: &str) -> Vec<Stroke> {
        let Some(page) = self.current_document.get_page(page_id) else {
            return Vec::new();
        };
        if page.selected_stroke_ids.is_empty() {
            return Vec::new();
        }
        page.strokes
            .iter()
            .filter(|stroke| {
                page.selected_stroke_ids
                    .iter()
                    .any(|selected_id| selected_id == &stroke.stroke_id)
            })
            .cloned()
            .collect()
    }

    pub fn delete_selection(&mut self, page_id: &str, _timestamp: u64) -> RenderPacket {
        let Some(page) = self.current_document.get_page_mut(page_id) else {
            return self.empty_packet(page_id.to_string());
        };
        let selected_stroke_ids = page.selected_stroke_ids.clone();
        if selected_stroke_ids.is_empty() {
            return self.selection_packet_for_page(page_id);
        }

        let mut deleted = Vec::new();
        let mut indices = Vec::new();
        for selected_id in &selected_stroke_ids {
            if let Some(index) = page
                .strokes
                .iter()
                .position(|stroke| &stroke.stroke_id == selected_id)
            {
                indices.push(index);
                deleted.push(page.strokes[index].clone());
            }
        }

        let (deleted_images, image_indices) = page.remove_images_by_ids(&selected_stroke_ids);

        if deleted.is_empty() && deleted_images.is_empty() {
            page.selected_stroke_ids.clear();
            return RenderPacket::selection(
                page_id.to_string(),
                Vec::new(),
                Vec::new(),
                self.bump_revision(),
            );
        }

        let mut deleted_ids: Vec<String> = deleted
            .iter()
            .map(|stroke| stroke.stroke_id.clone())
            .collect();
        let mut dirty_rects: Vec<Rect> = deleted.iter().map(|stroke| stroke.bounding_box).collect();
        page.remove_strokes_by_ids(&deleted_ids);
        page.selected_stroke_ids.clear();
        deleted_ids.extend(deleted_images.iter().map(|image| image.image_id.clone()));
        dirty_rects.extend(deleted_images.iter().map(|image| image.bounds()));

        let mut commands = Vec::new();
        if !deleted.is_empty() {
            commands.push(Command::DeleteStroke {
                page_id: page_id.to_string(),
                strokes: deleted,
                indices,
            });
        }
        if !deleted_images.is_empty() {
            commands.push(Command::DeleteImages {
                page_id: page_id.to_string(),
                images: deleted_images,
                indices: image_indices,
            });
        }
        let command = if commands.len() == 1 {
            commands.remove(0)
        } else {
            Command::Batch { commands }
        };
        self.undo_redo_manager.record(command);

        RenderPacket::deletion(
            page_id.to_string(),
            deleted_ids,
            dirty_rects,
            self.bump_revision(),
        )
    }

    /// Copy + delete of the selected STROKES. ponytail: there is no image
    /// clipboard, so selected images were not copied and must not be deleted.
    pub fn cut_selection(&mut self, page_id: &str, timestamp: u64) -> (Vec<Stroke>, RenderPacket) {
        let cut = self.copy_selection(page_id);
        if let Some(page) = self.current_document.get_page_mut(page_id) {
            let images = &page.images;
            page.selected_stroke_ids
                .retain(|id| !images.iter().any(|image| &image.image_id == id));
        }
        (cut, self.delete_selection(page_id, timestamp))
    }

    pub fn paste_strokes(
        &mut self,
        page_id: &str,
        strokes: &[Stroke],
        dx: f32,
        dy: f32,
        timestamp: u64,
    ) -> RenderPacket {
        if strokes.is_empty() || !dx.is_finite() || !dy.is_finite() {
            return self.selection_packet_for_page(page_id);
        }
        let Some(page) = self.current_document.get_page_mut(page_id) else {
            return self.empty_packet(page_id.to_string());
        };

        let mut pasted = Vec::with_capacity(strokes.len());
        for source in strokes {
            let mut stroke = source.clone();
            stroke.stroke_id = next_stroke_id();
            stroke.page_id = page_id.to_string();
            stroke.created_at = timestamp;
            stroke.updated_at = timestamp;
            translate_stroke(&mut stroke, dx, dy);
            pasted.push(stroke);
        }

        let selected_stroke_ids: Vec<String> = pasted
            .iter()
            .map(|stroke| stroke.stroke_id.clone())
            .collect();
        for stroke in &pasted {
            page.add_stroke(stroke.clone());
        }
        page.selected_stroke_ids = selected_stroke_ids.clone();

        let mut commands: Vec<Command> = pasted
            .iter()
            .cloned()
            .map(|stroke| Command::AddStroke {
                page_id: page_id.to_string(),
                stroke,
            })
            .collect();
        let command = if commands.len() == 1 {
            commands.remove(0)
        } else {
            Command::Batch { commands }
        };
        self.undo_redo_manager.record(command.clone());

        let mut packet =
            RenderPacket::from_strokes(page_id.to_string(), &pasted, false, self.bump_revision());
        packet.selected_stroke_ids = selected_stroke_ids;
        packet
    }
}
