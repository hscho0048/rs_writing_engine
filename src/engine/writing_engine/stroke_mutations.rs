use serde::Deserialize;

use super::WritingEngine;
use crate::geometry::{clamp_coordinate, Rect};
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
    /// The edit is undoable: the first text of a just-placed anchor joins its
    /// AddStroke entry, any later change records an UpdateStroke.
    /// Set a text anchor's content and, when given, its look: `font_size` is
    /// the stroke's style width, `color` its style colour, `bold` its
    /// `text_bold` flag. `None` leaves that attribute as it is.
    pub fn set_stroke_text(
        &mut self,
        page_id: &str,
        stroke_id: &str,
        text: Option<String>,
        font_size: Option<f32>,
        color: Option<String>,
        bold: Option<bool>,
    ) -> RenderPacket {
        let cleaned = text.filter(|value| !value.trim().is_empty());
        let (before, updated) = {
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
            let before = stroke.clone();
            stroke.text = cleaned;
            if let Some(font_size) = font_size.filter(|size| size.is_finite()) {
                stroke.style.width = font_size.clamp(8.0, 200.0);
            }
            if let Some(color) = color.filter(|value| !value.trim().is_empty()) {
                stroke.style.color = color;
            }
            if let Some(bold) = bold {
                stroke.text_bold = bold;
            }
            stroke.refresh_metrics();
            let updated = stroke.clone();
            page.invalidate_spatial_index();
            (before, updated)
        };
        let changed = before.text != updated.text
            || before.style != updated.style
            || before.text_bold != updated.text_bold;
        // An unchanged commit records nothing, so it cannot wipe the redo stack.
        if changed && !self.undo_redo_manager.amend_added_text(&updated) {
            self.undo_redo_manager.record(Command::UpdateStroke {
                page_id: page_id.to_string(),
                before,
                after: updated.clone(),
            });
        }
        RenderPacket::from_stroke(&updated, false, self.bump_revision())
    }

    /// Replace ink strokes with typed-text strokes, one per recognized line, as a
    /// single undo entry (`Command::Batch { [DeleteStroke, AddStroke × n] }`).
    /// Each conversion's `stroke_ids` may include ids that don't exist or already
    /// belong to a text stroke; those are ignored rather than deleted (a text
    /// stroke is never re-deleted by a later conversion pass). A conversion with
    /// no deletable ink left, or a non-finite / non-positive font size, is
    /// skipped; x/y are clamped and the font size is clamped to 14..=200. If
    /// nothing remains (or the page is unknown) no history is recorded and the
    /// empty current-page packet is returned.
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

            let is_deletable_ink = |id: &String| {
                page.strokes
                    .iter()
                    .any(|stroke| &stroke.stroke_id == id && stroke.tool_type != ToolType::Text)
            };
            // Skip conversions the host can't have meant: a non-finite or
            // non-positive font size, or no source ink left on the page (a
            // repeated/stale request would otherwise add an orphan text stroke).
            let conversions: Vec<TextConversion> = conversions
                .into_iter()
                .filter(|conversion| {
                    conversion.font_size.is_finite()
                        && conversion.font_size > 0.0
                        && conversion.stroke_ids.iter().any(is_deletable_ink)
                })
                .collect();
            if conversions.is_empty() {
                return self.empty_current_page_packet();
            }

            let mut deleted_ids: Vec<String> = Vec::new();
            for conversion in &conversions {
                for stroke_id in &conversion.stroke_ids {
                    if deleted_ids.contains(stroke_id) {
                        continue;
                    }
                    if is_deletable_ink(stroke_id) {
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
                        width: conversion.font_size.clamp(14.0, 200.0),
                        ..StrokeStyle::default()
                    };
                    let mut stroke = Stroke::new(
                        next_stroke_id(),
                        page_id.to_string(),
                        ToolType::Text,
                        style,
                        vec![StrokePoint::new(
                            clamp_coordinate(conversion.x),
                            clamp_coordinate(conversion.y),
                            0,
                        )],
                        0,
                    );
                    stroke.text = Some(conversion.text);
                    stroke.refresh_metrics();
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
