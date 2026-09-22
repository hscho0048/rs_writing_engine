use super::WritingEngine;
use crate::geometry::{clamp_coordinate, clamp_dimension, clamp_ratio, Point, Rect};
use crate::history::command::Command;
use crate::render::render_packet::RenderPacket;
use crate::selection::selection_transform::{scale_stroke, translate_stroke};
use crate::storage::page_data::ImageItem;
use crate::stroke::stroke::{next_stroke_id, Stroke};
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;
use crate::tool::{fountain_pen_tool, highlighter_tool, pen_tool, pencil_tool, text_tool};

impl WritingEngine {
    pub fn set_tool(&mut self, tool_type: ToolType) {
        self.current_style = Self::default_style_for_tool(&tool_type);
        self.current_tool = tool_type;
    }

    /// The currently active tool. Used by platform shells that generate
    /// input natively (e.g. the Windows pen overlay) and need the active
    /// tool for platform-neutral haptic waveform selection.
    pub fn current_tool(&self) -> &ToolType {
        &self.current_tool
    }

    /// The single source of tool style presets: platform shells (Tauri's
    /// `style_for_tool`) build on this instead of keeping their own table.
    pub fn default_style_for_tool(tool_type: &ToolType) -> StrokeStyle {
        match tool_type {
            ToolType::Pen | ToolType::Ballpoint => pen_tool::default_style(),
            ToolType::FountainPen => fountain_pen_tool::default_style(),
            ToolType::Pencil => pencil_tool::default_style(),
            ToolType::Highlighter => highlighter_tool::default_style(),
            ToolType::Eraser => StrokeStyle {
                pressure_enabled: false,
                smoothing_level: 0.0,
                ..StrokeStyle::pen("#FFFFFF", 24.0)
            },
            ToolType::Lasso => StrokeStyle::pen("#22685F", 2.0),
            ToolType::Shape => StrokeStyle::pen("#1D4ED8", 4.0),
            ToolType::Text => {
                let options = text_tool::TextToolOptions::default();
                StrokeStyle::pen(options.default_color, options.default_font_size)
            }
        }
    }

    /// Push the style new strokes are drawn with. The numeric fields are clamped
    /// because they arrive over IPC as host floats: a non-finite width would
    /// reach the ink path through every per-point width and through the stroke's
    /// bounding box, where it is a hang rather than a wide stroke.
    ///
    /// A style pushed while a stroke is in flight applies to the NEXT stroke;
    /// the one being drawn keeps what it started with (see `ActiveStroke`).
    pub fn set_style(&mut self, mut style: StrokeStyle) {
        style.width = clamp_dimension(style.width, StrokeStyle::default().width).max(0.1);
        style.opacity = clamp_ratio(style.opacity, 0.0, 1.0, 1.0);
        style.smoothing_level = clamp_ratio(style.smoothing_level, 0.0, 1.0, 0.0);
        style.pressure_sensitivity = clamp_ratio(style.pressure_sensitivity, 0.0, 3.0, 1.0);
        self.current_style = style;
    }

    pub fn set_gesture_mode(&mut self, enabled: bool) {
        self.is_gesture_mode = enabled;
    }

    /// Window after a pen lift during which a lone touch is rejected as palm.
    /// A per-device host preference, so the host owns the VALUE — but the engine
    /// owns applying it, because it is the side that sees a timestamp on every
    /// event. Pushed on change, never per event. 0 disables the gate.
    pub fn set_palm_rejection_ms(&mut self, milliseconds: u32) {
        self.palm_rejection_ms = milliseconds;
    }

    pub fn palm_rejection_ms(&self) -> u32 {
        self.palm_rejection_ms
    }

    /// Toggle scribble-to-erase (default on). A host preference, pushed once
    /// on change — see `eraser::scribble` and `handle_writing_event`'s
    /// PointerUp branch.
    pub fn set_scribble_erase_enabled(&mut self, enabled: bool) {
        self.scribble_erase_enabled = enabled;
    }

    /// Hold-at-stroke-end snap-to-shape delay in ms (default 400; 0 disables).
    /// A host preference, pushed once on change — see `shape::hold_snap`.
    pub fn set_hold_snap_ms(&mut self, milliseconds: u64) {
        self.hold_snap_ms = milliseconds;
    }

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
