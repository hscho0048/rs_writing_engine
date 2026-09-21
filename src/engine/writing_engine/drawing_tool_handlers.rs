use super::WritingEngine;
use crate::geometry::Point;
use crate::input::input_event::{InputEvent, InputEventType};
use crate::render::render_packet::RenderPacket;
use crate::selection::lasso_selection::LassoPath;
use crate::selection::selection_engine::select_by_lasso;
use crate::shape::shape_fit::{fit_shape, rectangle_outline_points};
use crate::shape::shape_model::ShapeType;
use crate::storage::page_data::PageData;
use crate::stroke::stroke_builder::StrokeBuilder;
use crate::stroke::stroke_point::StrokePoint;
use crate::tool::tool_type::ToolType;

/// Image ids a finished lasso selects: every image whose bbox centre is inside
/// the lasso, or — for a tap (lasso bbox diagonal < 6) that selected no ink —
/// the topmost image under the tap point.
fn select_images(page: &PageData, lasso: &LassoPath, no_ink_selected: bool) -> Vec<String> {
    let bounds = lasso.bounding_box();
    if bounds.width.hypot(bounds.height) < 6.0 {
        if !no_ink_selected {
            return Vec::new();
        }
        let tap = bounds.center();
        return page
            .images
            .iter()
            .rev()
            .find(|image| image.bounds().contains_point(tap))
            .map(|image| vec![image.image_id.clone()])
            .unwrap_or_default();
    }
    if lasso.points.len() < 3 {
        return Vec::new();
    }
    page.images
        .iter()
        .filter(|image| lasso.contains_point(image.bounds().center()))
        .map(|image| image.image_id.clone())
        .collect()
}

impl WritingEngine {
    pub(super) fn handle_shape_event(&mut self, event: InputEvent) -> RenderPacket {
        if !Self::accepts_drawing_pointer(&event) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let stroke_point = StrokePoint::from_event(&event, page_point.x, page_point.y);

        match &event.event_type {
            InputEventType::PointerDown => {
                let mut builder = StrokeBuilder::new(
                    event.page_id.clone(),
                    ToolType::Shape,
                    self.current_style.clone(),
                    event.timestamp,
                )
                .with_audio_metadata(event.audio_session_id.clone(), event.audio_time_ms);
                builder.add_point(stroke_point);
                let Some(preview) = builder.build_line_preview() else {
                    return self.empty_event_packet(&event);
                };
                self.active_stroke_builder = Some(builder);
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerMove => {
                let Some(builder) = self.active_stroke_builder.as_mut() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let Some(preview) = builder.build_line_preview() else {
                    return self.empty_event_packet(&event);
                };
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerUp => {
                let Some(mut builder) = self.active_stroke_builder.take() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                // #7: classify the raw gesture (before finish_line consumes the
                // builder) so a confidently hand-drawn rectangle normalizes into a
                // clean outline instead of the tool's default first->last straight
                // line. Anything that doesn't clearly read as a rectangle keeps the
                // existing straight-line behavior unchanged — this only ever adds a
                // new outcome, never removes the old one. Conservative confidence
                // gate (0.82) is fixed: there is no stored preference or engine-state
                // field wiring it up to be configured (see former ShapeToolOptions).
                const SHAPE_CONFIDENCE_THRESHOLD: f32 = 0.82;
                let normalized_rectangle = fit_shape(builder.points())
                    .filter(|model| {
                        model.shape_type == ShapeType::Rectangle
                            && model.confidence >= SHAPE_CONFIDENCE_THRESHOLD
                    })
                    .map(|model| rectangle_outline_points(model.bounding_box, event.timestamp));
                let stroke = match normalized_rectangle {
                    Some(points) => builder.finish_shape(points),
                    None => builder.finish_line(),
                };
                let Some(stroke) = stroke else {
                    return self.empty_event_packet(&event);
                };
                self.commit_stroke(stroke, event.timestamp)
            }
            _ => self.empty_event_packet(&event),
        }
    }

    pub(super) fn handle_text_event(&mut self, event: InputEvent) -> RenderPacket {
        if !matches!(&event.event_type, InputEventType::PointerDown) {
            return self.empty_event_packet(&event);
        }
        if !Self::accepts_drawing_pointer(&event) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let stroke_point = StrokePoint::from_event(&event, page_point.x, page_point.y);
        let stroke = StrokeBuilder::new(
            event.page_id.clone(),
            ToolType::Text,
            self.current_style.clone(),
            event.timestamp,
        )
        .with_audio_metadata(event.audio_session_id.clone(), event.audio_time_ms)
        .tap_point(stroke_point)
        .finish()
        .expect("text anchor builder contains one point");
        self.commit_stroke(stroke, event.timestamp)
    }

    pub(super) fn handle_lasso_event(&mut self, event: InputEvent) -> RenderPacket {
        if !Self::accepts_drawing_pointer(&event) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let stroke_point = StrokePoint::from_event(&event, page_point.x, page_point.y);

        match &event.event_type {
            InputEventType::PointerDown => {
                let mut builder = StrokeBuilder::new(
                    event.page_id.clone(),
                    ToolType::Lasso,
                    self.current_style.clone(),
                    event.timestamp,
                );
                builder.add_point(stroke_point);
                let preview = builder.build_preview();
                builder.mark_preview_emitted();
                self.active_stroke_builder = Some(builder);
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerMove => {
                let Some(builder) = self.active_stroke_builder.as_mut() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let Some(preview_delta) = builder.build_preview_delta() else {
                    return self.empty_event_packet(&event);
                };
                let start_index = builder
                    .preview_emitted_point_count()
                    .saturating_sub(preview_delta.points.len());
                RenderPacket::from_stroke_segment(
                    &preview_delta,
                    start_index,
                    true,
                    self.bump_revision(),
                )
            }
            InputEventType::PointerUp => {
                let Some(mut builder) = self.active_stroke_builder.take() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let Some(lasso_stroke) = builder.finish() else {
                    return self.empty_event_packet(&event);
                };
                let lasso = LassoPath {
                    points: lasso_stroke
                        .points
                        .iter()
                        .map(|point| Point::new(point.x, point.y))
                        .collect(),
                };
                let selected_stroke_ids = self
                    .current_document
                    .get_page(&event.page_id)
                    .map(|page| {
                        let mut ids = select_by_lasso(page, &lasso).selected_stroke_ids;
                        ids.extend(select_images(page, &lasso, ids.is_empty()));
                        ids
                    })
                    .unwrap_or_default();

                if let Some(page) = self.current_document.get_page_mut(&event.page_id) {
                    page.selected_stroke_ids = selected_stroke_ids.clone();
                }

                RenderPacket::selection(
                    event.page_id,
                    selected_stroke_ids,
                    vec![lasso_stroke.stroke_id],
                    self.bump_revision(),
                )
            }
            _ => self.empty_event_packet(&event),
        }
    }
}
