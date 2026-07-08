impl WritingEngine {
    /// Restore committed strokes into the render cache (never as active preview).
    fn cache_upsert(&mut self, strokes: &[Stroke]) {
        for stroke in strokes {
            self.render_cache
                .upsert(RenderItem::from_stroke(stroke, false));
        }
    }

    /// Drop strokes from the render cache by id.
    fn cache_remove(&mut self, ids: &[String]) {
        for id in ids {
            self.render_cache.remove(id);
        }
    }

    fn merge_render_packet(target: &mut RenderPacket, packet: RenderPacket) {
        if packet.full_redraw {
            *target = packet;
            return;
        }

        target.page_id = packet.page_id;
        target.render_items.extend(packet.render_items);
        target.dirty_regions.extend(packet.dirty_regions);
        target.deleted_stroke_ids.extend(packet.deleted_stroke_ids);
        if !packet.selected_stroke_ids.is_empty() {
            target.selected_stroke_ids = packet.selected_stroke_ids;
        }
        target.full_redraw = target.full_redraw || packet.full_redraw;
        target.revision = packet.revision;
    }

    fn to_page_point(&self, event: &InputEvent) -> Point {
        screen_to_page(event.x, event.y, self.viewport)
    }

    fn eraser_centers_for_event(
        &mut self,
        event: &InputEvent,
        page_point: Point,
        radius: f32,
    ) -> Vec<Point> {
        match &event.event_type {
            InputEventType::PointerDown => {
                self.active_eraser_positions
                    .insert(event.pointer_id, page_point);
                vec![page_point]
            }
            InputEventType::PointerMove | InputEventType::PointerUp => {
                let centers = if let Some(previous) =
                    self.active_eraser_positions.get(&event.pointer_id).copied()
                {
                    sample_eraser_path(previous, page_point, radius)
                } else {
                    vec![page_point]
                };

                if matches!(&event.event_type, InputEventType::PointerUp) {
                    self.active_eraser_positions.remove(&event.pointer_id);
                } else {
                    self.active_eraser_positions
                        .insert(event.pointer_id, page_point);
                }
                centers
            }
            _ => Vec::new(),
        }
    }

    fn empty_current_page_packet(&self) -> RenderPacket {
        self.empty_packet(self.current_page_id.clone())
    }

    fn empty_event_packet(&self, event: &InputEvent) -> RenderPacket {
        self.empty_packet(event.page_id.clone())
    }

    fn empty_packet(&self, page_id: impl Into<String>) -> RenderPacket {
        RenderPacket::empty(page_id, self.revision)
    }

    fn accepts_drawing_pointer(event: &InputEvent) -> bool {
        matches!(&event.pointer_type, PointerType::Pen | PointerType::Mouse)
            || (matches!(&event.pointer_type, PointerType::Touch) && event.allow_touch_drawing)
    }

    fn temporary_tool_for_event(event: &InputEvent) -> Option<ToolType> {
        if let Some(tool_type) = event.temporary_tool_type.clone() {
            return Some(tool_type);
        }
        if event.has_stylus_eraser_intent() {
            return Some(ToolType::Eraser);
        }
        None
    }

    fn apply_temporary_style_overrides(&mut self, event: &InputEvent) {
        if let Some(width) = event.temporary_tool_width {
            self.current_style.width = width.max(0.1);
        }
    }

    fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.saturating_add(1);
        self.revision
    }
}
