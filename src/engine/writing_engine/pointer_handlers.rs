use super::{ActiveStroke, WritingEngine};
use crate::eraser::scribble::{is_scribble, scribble_targets};
use crate::geometry::{clamp_coordinate, clamp_dimension, Point};
use crate::input::input_event::{InputEvent, InputEventType, PointerType};
use crate::input::touch_blocker::{InputDisposition, TouchBlocker};
use crate::pdf::pdf_export_model::PdfExportOptions;
use crate::pdf::pdf_writer::{export_document_to_pdf, PdfExportError};
use crate::render::render_packet::RenderPacket;
use crate::shape::hold_snap::HoldSnap;
use crate::stroke::stroke_builder::StrokeBuilder;
use crate::stroke::stroke_point::StrokePoint;
use crate::stroke::stroke_style::StrokeStyle;
use crate::tool::tool_type::ToolType;
use crate::transform::coordinate_mapper::screen_to_page;

impl WritingEngine {
    /// Event coordinates in page space, clamped into the finite range.
    ///
    /// This is the single choke point where host coordinates become engine
    /// geometry, so it is where they are made safe: `x`/`y` arrive as JSON
    /// floats over IPC, and serde parses an out-of-range literal such as `1e39`
    /// into `f32::INFINITY` rather than failing. An infinite coordinate does not
    /// draw a big stroke — it hangs the ink path resampler forever, under the
    /// host's single engine mutex. See [`clamp_coordinate`].
    pub(super) fn to_page_point(&self, event: &InputEvent) -> Point {
        let point = screen_to_page(event.x, event.y, self.viewport);
        Point::new(clamp_coordinate(point.x), clamp_coordinate(point.y))
    }

    pub(super) fn empty_event_packet(&self, event: &InputEvent) -> RenderPacket {
        self.empty_packet(event.page_id.clone())
    }

    pub(super) fn accepts_drawing_pointer(event: &InputEvent) -> bool {
        matches!(&event.pointer_type, PointerType::Pen | PointerType::Mouse)
            || (matches!(&event.pointer_type, PointerType::Touch) && event.allow_touch_drawing)
    }

    pub(super) fn temporary_tool_for_event(event: &InputEvent) -> Option<ToolType> {
        if let Some(tool_type) = event.temporary_tool_type.clone() {
            return Some(tool_type);
        }
        if event.has_stylus_eraser_intent() {
            return Some(ToolType::Eraser);
        }
        None
    }

    /// The tool+style a stroke beginning with this event would use: the
    /// per-event stylus remap if there is one (which brings its own tool
    /// defaults, exactly as `set_tool` would, then the host's width override),
    /// otherwise the engine's canonical pair.
    fn stroke_tool_at_start(&self, event: &InputEvent) -> ActiveStroke {
        let eraser_mode = event.eraser_mode.clone();
        let pointer_id = event.pointer_id;
        match Self::temporary_tool_for_event(event) {
            Some(tool) => {
                let mut style = Self::default_style_for_tool(&tool);
                if let Some(width) = event.temporary_tool_width {
                    style.width = clamp_dimension(width, style.width).max(0.1);
                }
                ActiveStroke {
                    tool,
                    style,
                    eraser_mode,
                    pointer_id,
                }
            }
            None => ActiveStroke {
                tool: self.current_tool.clone(),
                style: self.current_style.clone(),
                eraser_mode,
                pointer_id,
            },
        }
    }

    /// Resolve which tool handles this event, and latch it on pen-down.
    ///
    /// A stroke already in flight keeps the tool it started with — see
    /// [`ActiveStroke`] for why. Events arriving with no stroke in flight (a
    /// stray move, a hover) resolve per event, which is what every event did
    /// before the latch existed.
    ///
    /// Returns the tool by value plus whether it is a latch the caller must put
    /// back into `active_stroke` afterwards: an in-flight stroke's latch is
    /// taken out and returned, not cloned per event — only pen-down builds
    /// one (the one clone per stroke).
    fn take_stroke_tool(&mut self, event: &InputEvent) -> (ActiveStroke, bool) {
        if matches!(event.event_type, InputEventType::PointerDown) {
            return (self.stroke_tool_at_start(event), true);
        }
        match self.active_stroke.take() {
            Some(active) => (active, true),
            None => (self.stroke_tool_at_start(event), false),
        }
    }

    /// Drop the stroke under the pointer and tell the host it is gone.
    ///
    /// The engine used to answer a cancel with an empty packet, which the host
    /// cannot tell apart from "nothing happened" — so the wet preview it had
    /// been drawing stayed on screen as a ghost. `discarded_stroke_ids` names
    /// the preview items that must be dropped. Cancel still DISCARDS rather
    /// than commits; see CONTRACT.md.
    fn discard_active_stroke(&mut self, event: &InputEvent) -> RenderPacket {
        self.active_eraser_positions.remove(&event.pointer_id);
        self.discard_builder()
            .unwrap_or_else(|| self.empty_current_page_packet())
    }

    fn discard_builder(&mut self) -> Option<RenderPacket> {
        let builder = self.active_stroke_builder.take()?;
        let (page_id, stroke_id, bounds) = builder.discarded_preview();
        Some(RenderPacket::discard(page_id, vec![stroke_id], vec![bounds], self.bump_revision()))
    }

    pub fn handle_pointer_event(&mut self, event: InputEvent) -> RenderPacket {
        self.viewport = event.viewport();
        if !event.page_id.is_empty() {
            self.current_page_id = event.page_id.clone();
        }

        let disposition = TouchBlocker::classify(
            &event,
            &self.pointer_state,
            self.palm_rejection_ms,
        );

        self.pointer_state.update(&event);

        if !matches!(disposition, InputDisposition::Draw) {
            return self.empty_event_packet(&event);
        }

        // One stroke at a time, owned by the pointer that started it. The builder
        // used to be pointer-agnostic, so a cancel/up from ANY pointer discarded
        // or committed whatever stroke was in flight: the browser's pen-takeover
        // cancel (RC-7) threw away the native overlay's stroke, whose own pen-up
        // then got an empty packet — its ink lost and the host's stroke owner
        // never released. Another pointer's move/up/cancel/leave is now answered
        // with an empty packet and leaves the stroke alone.
        let is_down = matches!(event.event_type, InputEventType::PointerDown);
        if !is_down
            && self
                .active_stroke
                .as_ref()
                .is_some_and(|active| active.pointer_id != event.pointer_id)
        {
            return self.empty_event_packet(&event);
        }
        // A down, from any pointer, takes over: the stroke still in flight is
        // DISCARDED and named in `discarded_stroke_ids` so the host can un-draw
        // its wet ink (it used to be silently overwritten, RC-A). Refusing the
        // down instead would break the overlay's takeover of a browser stroke,
        // and would wedge the pen for good whenever an owner's terminal event is
        // lost. See CONTRACT.md, "A stroke owns its tool".
        let superseded = if is_down { self.discard_builder() } else { None };

        // v2-3: the tool is NOT read off the event. It used to be — every event
        // carried `tool_type` and this synced from it — and because `set_tool`
        // resets the style to that tool's defaults, the sync silently discarded
        // whatever style the host had pushed. That is what forced the host to
        // re-send the style before every single pen-down. The engine now holds
        // the canonical tool+style, changed only through `set_tool` /
        // `set_style` (the shell's `writing_engine_set_tool_style` does both
        // atomically). `event.tool_type` survives as informational metadata for
        // haptics and diagnostics.
        //
        // `event.temporary_tool_type` is a different field and still decides the
        // tool — but only at pen-down, like every other tool source. Once a
        // stroke is in flight the tool it started with owns it to the end
        // (`take_stroke_tool`), so neither a barrel button pressed mid-stroke
        // nor a `set_tool` from the host can re-route a stroke already being
        // drawn. The canonical pair is restored below, so a host push during a
        // stroke lands on the next one.
        //
        // Swapped, not cloned: the latched pair trades places with the
        // canonical one for the dispatch and trades back after it. The handlers
        // never write `current_tool`/`current_style` (only `set_tool`/`set_style`
        // do), so the swap back restores both exactly.
        let (mut active, latched) = self.take_stroke_tool(&event);
        std::mem::swap(&mut self.current_tool, &mut active.tool);
        std::mem::swap(&mut self.current_style, &mut active.style);
        // The eraser handler reads this off the event, so the latched value is
        // written back onto it rather than threaded through a second argument.
        let mut event = event;
        event.eraser_mode = active.eraser_mode.clone();
        let ends_stroke = matches!(
            event.event_type,
            InputEventType::PointerUp | InputEventType::PointerCancel | InputEventType::PointerLeave
        );

        let packet = match &event.event_type {
            // Hover produces no feedback engine-side (any hover cursor is the
            // shell's job); acknowledge with an empty packet.
            InputEventType::PointerHover => self.empty_event_packet(&event),
            InputEventType::PointerLeave | InputEventType::PointerCancel => {
                self.discard_active_stroke(&event)
            }
            _ if self.current_tool.is_writing_tool() => self.handle_writing_event(event),
            _ if matches!(self.current_tool, ToolType::Shape) => self.handle_shape_event(event),
            _ if matches!(self.current_tool, ToolType::Text) => self.handle_text_event(event),
            _ if matches!(self.current_tool, ToolType::Eraser) => self.handle_eraser_event(event),
            _ if matches!(self.current_tool, ToolType::Lasso) => self.handle_lasso_event(event),
            _ => self.empty_current_page_packet(),
        };

        std::mem::swap(&mut self.current_tool, &mut active.tool);
        std::mem::swap(&mut self.current_style, &mut active.style);
        if ends_stroke {
            self.active_stroke = None;
        } else if latched {
            self.active_stroke = Some(active);
        }

        match superseded {
            Some(mut discarded) => {
                discarded.merge(packet);
                discarded
            }
            None => packet,
        }
    }

    pub fn undo(&mut self) -> RenderPacket {
        let Some(command) = self.undo_redo_manager.pop_undo() else {
            return self.empty_current_page_packet();
        };
        let packet = self.apply_undo(&command);
        self.undo_redo_manager.push_redo(command);
        packet
    }

    pub fn redo(&mut self) -> RenderPacket {
        let Some(command) = self.undo_redo_manager.pop_redo() else {
            return self.empty_current_page_packet();
        };
        let packet = self.apply_redo(&command);
        self.undo_redo_manager.push_undo(command);
        packet
    }

    pub fn can_undo(&self) -> bool {
        self.undo_redo_manager.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo_redo_manager.can_redo()
    }

    /// Compact: this string crosses the FFI (`writing_engine_save_document_json`);
    /// pretty-printing doubled it.
    pub fn save_document_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&self.current_document)
    }

    pub fn load_document_json(json: &str) -> Result<Self, serde_json::Error> {
        let document = serde_json::from_str(json)?;
        Ok(Self::from_document(document))
    }

    pub fn export_pdf(&self, options: PdfExportOptions) -> Result<Vec<u8>, PdfExportError> {
        export_document_to_pdf(&self.current_document, &options, &self.export_search_entries())
    }

    /// Hold-to-snap applies to pen tools only (never the highlighter).
    fn hold_snap_active(&self) -> bool {
        self.hold_snap_ms > 0
            && self.current_tool.is_writing_tool()
            && !matches!(self.current_tool, ToolType::Highlighter)
    }

    /// The pen's style, flattened for a snapped shape.
    fn snap_style(&self) -> StrokeStyle {
        StrokeStyle {
            pressure_enabled: false,
            tilt_enabled: false,
            ..self.current_style.clone()
        }
    }

    /// Hold-to-snap for a PointerMove whose point is already in the builder.
    /// `None` = not involved; the ordinary delta preview runs. Otherwise the
    /// packet to return: the snapped shape or a full raw preview (cancel) when
    /// the host's view must change, or empty while the snap stays shown (or the
    /// change lands on a suppressed sample, and is re-sent on the next one).
    fn hold_snap_move(&mut self, event: &InputEvent, at: Point) -> Option<RenderPacket> {
        if !self.hold_snap_active() {
            // Snapping was turned off while the host still shows the shape: the
            // raw delta would continue a preview the host doesn't have, so send
            // the same full raw preview a cancel does.
            if !self.hold_snap.shown || event.suppress_preview {
                return None;
            }
            self.hold_snap = HoldSnap::default();
            let builder = self.active_stroke_builder.as_mut()?;
            let preview = builder.build_preview();
            builder.mark_preview_emitted();
            return Some(RenderPacket::from_stroke(&preview, true, self.bump_revision()));
        }
        let style = self.snap_style();
        let builder = self.active_stroke_builder.as_mut()?;
        self.hold_snap
            .track(at, event.timestamp, self.hold_snap_ms, builder.points());
        let snapped = self.hold_snap.snapped.is_some();
        if snapped == self.hold_snap.shown {
            return snapped.then(|| self.empty_event_packet(event));
        }
        if event.suppress_preview {
            return Some(self.empty_event_packet(event));
        }
        self.hold_snap.shown = snapped;
        let stroke = match &self.hold_snap.snapped {
            Some(points) => builder.build_as(ToolType::Shape, style, points.clone()),
            None => {
                let preview = builder.build_preview();
                builder.mark_preview_emitted();
                preview
            }
        };
        Some(RenderPacket::from_stroke(&stroke, true, self.bump_revision()))
    }

    fn handle_writing_event(&mut self, event: InputEvent) -> RenderPacket {
        if !Self::accepts_drawing_pointer(&event) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let stroke_point = StrokePoint::from_event(&event, page_point.x, page_point.y);

        match &event.event_type {
            InputEventType::PointerDown => {
                let mut builder = StrokeBuilder::new(
                    event.page_id.clone(),
                    self.current_tool.clone(),
                    self.current_style.clone(),
                    event.timestamp,
                )
                .with_audio_metadata(event.audio_session_id.clone(), event.audio_time_ms);
                builder.add_point(stroke_point);
                let preview = builder.build_preview();
                builder.mark_preview_emitted();
                self.active_stroke_builder = Some(builder);
                self.hold_snap = HoldSnap::new(page_point, event.timestamp);
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerMove => {
                let Some(builder) = self.active_stroke_builder.as_mut() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                if let Some(packet) = self.hold_snap_move(&event, page_point) {
                    return packet;
                }
                let builder = self
                    .active_stroke_builder
                    .as_mut()
                    .expect("checked above");
                if event.suppress_preview {
                    // The shell won't render this frame: record the point but
                    // leave the preview bookkeeping untouched so nothing the
                    // screen never saw is marked as emitted.
                    return self.empty_event_packet(&event);
                }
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

                // Hold check first, so a hold with no intermediate events still
                // snaps at lift; a snapped stroke commits as a shape.
                if self.hold_snap_active() {
                    self.hold_snap.track(
                        page_point,
                        event.timestamp,
                        self.hold_snap_ms,
                        builder.points(),
                    );
                    if let Some(points) = self.hold_snap.snapped.take() {
                        let stroke = builder.finish_as(ToolType::Shape, self.snap_style(), points);
                        return self.commit_stroke(stroke, event.timestamp);
                    }
                }

                if self.scribble_erase_enabled
                    && !matches!(self.current_tool, ToolType::Highlighter)
                    && is_scribble(builder.points())
                {
                    let targets = self
                        .current_document
                        .get_page(&event.page_id)
                        .map(|page| scribble_targets(page, builder.points(), builder.style().width))
                        .unwrap_or_default();
                    if !targets.is_empty() {
                        return self.erase_by_scribble(builder, targets, &event);
                    }
                }

                let Some(stroke) = builder.finish() else {
                    return self.empty_event_packet(&event);
                };
                self.commit_stroke(stroke, event.timestamp)
            }
            _ => self.empty_event_packet(&event),
        }
    }
}
