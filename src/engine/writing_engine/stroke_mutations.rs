use serde::Deserialize;

use super::WritingEngine;
use crate::geometry::Rect;
use crate::history::command::Command;
use crate::render::render_packet::RenderPacket;
use crate::stroke::stroke::{next_stroke_id, Stroke};
use crate::stroke::stroke_point::StrokePoint;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;

/// One recognized line to turn into a text stroke: `convert_strokes_to_text`'s
/// per-line input. Field names are already snake_case, matching the JSON the
/// frontend sends (see `OcrResult`, which follows the same convention).
#[derive(Clone, Debug, Deserialize)]
pub struct TextConversion {
    pub stroke_ids: Vec<String>,
    pub x: f32,
    pub y: f32,
    pub font_size: f32,
    pub color: String,
    pub text: String,
}

impl WritingEngine {
    pub(super) fn commit_stroke(&mut self, stroke: Stroke, _timestamp: u64) -> RenderPacket {
        let page_id = stroke.page_id.clone();

        let command = Command::AddStroke {
            page_id: page_id.clone(),
            stroke: stroke.clone(),
        };
        self.undo_redo_manager.record(command.clone());

        // Build the packet from the finished stroke, then move it into the page
        // (undo stack already owns its copy), so it is never cloned just to be
        // dropped.
        let packet = RenderPacket::from_stroke(&stroke, false, self.bump_revision());
        self.current_document
            .ensure_page(&page_id, 1080.0, 1920.0)
            .add_stroke(stroke);
        packet
    }

    /// Set (or clear) the typed text content of a text-anchor stroke and return a
    /// render packet that updates just that item. Empty/whitespace text clears it.
    /// The stroke stays undoable as a whole via its original AddStroke command.
    pub fn set_stroke_text(
        &mut self,
        page_id: &str,
        stroke_id: &str,
        text: Option<String>,
    ) -> RenderPacket {
        let cleaned = text.filter(|value| !value.trim().is_empty());
        let updated = {
            let Some(page) = self.current_document.get_page_mut(page_id) else {
                return self.empty_current_page_packet();
            };
            let Some(stroke) = page
                .strokes
                .iter_mut()
                .find(|stroke| stroke.stroke_id == stroke_id)
            else {
                return self.empty_current_page_packet();
            };
            stroke.text = cleaned;
            stroke.clone()
        };
        RenderPacket::from_stroke(&updated, false, self.bump_revision())
    }

    /// Replace ink strokes with typed-text strokes, one per recognized line, as a
    /// single undo entry (`Command::Batch { [DeleteStroke, AddStroke × n] }`).
    /// Each conversion's `stroke_ids` may include ids that don't exist or already
    /// belong to a text stroke; those are ignored rather than deleted (a text
    /// stroke is never re-deleted by a later conversion pass). Empty
    /// `conversions` or an unknown page records no history and returns the empty
    /// current-page packet.
    pub fn convert_strokes_to_text(
        &mut self,
        page_id: &str,
        conversions: Vec<TextConversion>,
    ) -> RenderPacket {
        if conversions.is_empty() {
            return self.empty_current_page_packet();
        }

        let (deleted_ids, indices, deleted_strokes, dirty_rects, new_strokes) = {
            let Some(page) = self.current_document.get_page_mut(page_id) else {
                return self.empty_current_page_packet();
            };

            let mut deleted_ids: Vec<String> = Vec::new();
            for conversion in &conversions {
                for stroke_id in &conversion.stroke_ids {
                    if deleted_ids.contains(stroke_id) {
                        continue;
                    }
                    let is_deletable_ink = page.strokes.iter().any(|stroke| {
                        &stroke.stroke_id == stroke_id && stroke.tool_type != ToolType::Text
                    });
                    if is_deletable_ink {
                        deleted_ids.push(stroke_id.clone());
                    }
                }
            }

            let indices: Vec<usize> = deleted_ids
                .iter()
                .map(|id| {
                    page.strokes
                        .iter()
                        .position(|stroke| &stroke.stroke_id == id)
                        .unwrap_or(usize::MAX)
                })
                .collect();
            let deleted_strokes: Vec<Stroke> = deleted_ids
                .iter()
                .filter_map(|id| page.strokes.iter().find(|stroke| &stroke.stroke_id == id))
                .cloned()
                .collect();
            let dirty_rects: Vec<Rect> = deleted_strokes
                .iter()
                .map(|stroke| stroke.bounding_box)
                .collect();

            page.remove_strokes_by_ids(&deleted_ids);

            let new_strokes: Vec<Stroke> = conversions
                .into_iter()
                .map(|conversion| {
                    let style = StrokeStyle {
                        color: conversion.color,
                        width: conversion.font_size,
                        ..StrokeStyle::default()
                    };
                    let mut stroke = Stroke::new(
                        next_stroke_id(),
                        page_id.to_string(),
                        ToolType::Text,
                        style,
                        vec![StrokePoint::new(conversion.x, conversion.y, 0)],
                        0,
                    );
                    stroke.text = Some(conversion.text);
                    stroke
                })
                .collect();

            for stroke in &new_strokes {
                page.add_stroke(stroke.clone());
            }

            (deleted_ids, indices, deleted_strokes, dirty_rects, new_strokes)
        };

        let mut commands = vec![Command::DeleteStroke {
            page_id: page_id.to_string(),
            strokes: deleted_strokes,
            indices,
        }];
        commands.extend(new_strokes.iter().map(|stroke| Command::AddStroke {
            page_id: page_id.to_string(),
            stroke: stroke.clone(),
        }));
        self.undo_redo_manager.record(Command::Batch { commands });

        RenderPacket::replacement(
            page_id.to_string(),
            deleted_ids,
            &new_strokes,
            dirty_rects,
            self.bump_revision(),
        )
    }
}
