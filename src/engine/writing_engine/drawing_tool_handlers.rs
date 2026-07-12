use super::WritingEngine;
use crate::geometry::Point;
use crate::input::input_event::{InputEvent, InputEventType};
use crate::render::render_packet::RenderPacket;
use crate::selection::lasso_selection::LassoPath;
use crate::selection::selection_engine::select_by_lasso;
use crate::stroke::stroke_builder::StrokeBuilder;
use crate::stroke::stroke_point::StrokePoint;
use crate::tool::tool_type::ToolType;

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
                let Some(stroke) = builder.finish_line() else {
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
                    .map(|page| select_by_lasso(page, &lasso).selected_stroke_ids)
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
