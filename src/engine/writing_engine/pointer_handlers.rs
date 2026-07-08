impl WritingEngine {
    pub fn handle_pointer_event(&mut self, event: InputEvent) -> RenderPacket {
        self.viewport = event.viewport();
        if !event.page_id.is_empty() {
            self.current_page_id = event.page_id.clone();
        }

        let disposition = TouchBlocker::classify(&event, &self.pointer_state, self.is_gesture_mode);

        self.pointer_state.update(&event);

        if !matches!(disposition, InputDisposition::Draw) {
            return self.empty_event_packet(&event);
        }

        if let Some(tool_type) = event
            .tool_type
            .clone()
            .filter(|tool_type| tool_type != &self.current_tool)
        {
            self.set_tool(tool_type);
        }

        let base_tool = self.current_tool.clone();
        let base_style = self.current_style.clone();
        let temporary_tool = Self::temporary_tool_for_event(&event);
        if let Some(tool_type) = temporary_tool.clone() {
            self.set_tool(tool_type);
            self.apply_temporary_style_overrides(&event);
        }

        let packet = match &event.event_type {
            InputEventType::PointerHover => self.handle_hover(event),
            InputEventType::PointerLeave | InputEventType::PointerCancel => {
                self.hover_state.clear();
                self.active_stroke_builder = None;
                self.active_eraser_positions.remove(&event.pointer_id);
                self.empty_current_page_packet()
            }
            _ if self.current_tool.is_writing_tool() => self.handle_writing_event(event),
            _ if matches!(self.current_tool, ToolType::Shape) => self.handle_shape_event(event),
            _ if matches!(self.current_tool, ToolType::Text) => self.handle_text_event(event),
            _ if matches!(self.current_tool, ToolType::Eraser) => self.handle_eraser_event(event),
            _ if matches!(self.current_tool, ToolType::Lasso) => self.handle_lasso_event(event),
            _ => self.empty_current_page_packet(),
        };

        if temporary_tool.is_some() {
            self.current_tool = base_tool;
            self.current_style = base_style;
        }

        packet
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

    pub fn save_document_json(&self) -> Result<String, serde_json::Error> {
        serializer::to_json(&self.current_document)
    }

    pub fn load_document_json(json: &str) -> Result<Self, serde_json::Error> {
        let document = deserializer::from_json(json)?;
        Ok(Self::from_document(document))
    }

    pub fn apply_ocr_result(&mut self, result: OcrResult) {
        self.search_index.apply_ocr_result(result);
    }

    pub fn apply_ocr_results(&mut self, results: impl IntoIterator<Item = OcrResult>) {
        self.search_index.apply_ocr_results(results);
    }

    pub fn search_handwriting(&self, text: &str) -> Vec<SearchResult> {
        self.search_index.search_text(text)
    }

    pub fn search_handwriting_with_query(&self, query: SearchQuery) -> Vec<SearchResult> {
        self.search_index.search(&query)
    }

    pub fn search_index(&self) -> &SearchIndex {
        &self.search_index
    }

    pub fn search_index_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&self.search_index)
    }

    pub fn export_pdf(&self, options: PdfExportOptions) -> Result<Vec<u8>, PdfExportError> {
        export_document_to_pdf(&self.current_document, &options, &self.search_index.entries)
    }

    fn handle_hover(&mut self, event: InputEvent) -> RenderPacket {
        let page_point = self.to_page_point(&event);
        self.hover_state.pointer_id = Some(event.pointer_id);
        self.hover_state.page_id = Some(event.page_id.clone());
        self.hover_state.position = Some(page_point);
        self.hover_state.tool_type = Some(self.current_tool.clone());
        self.hover_state.radius = self.current_style.width / 2.0;
        self.empty_event_packet(&event)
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
                self.active_stroke_builder = Some(builder);
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerMove => {
                let Some(builder) = self.active_stroke_builder.as_mut() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let preview = builder.build_preview();
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerUp => {
                let Some(mut builder) = self.active_stroke_builder.take() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let Some(stroke) = builder.finish() else {
                    return self.empty_event_packet(&event);
                };
                self.commit_stroke(stroke, event.timestamp)
            }
            _ => self.empty_event_packet(&event),
        }
    }

    fn handle_eraser_event(&mut self, event: InputEvent) -> RenderPacket {
        if !matches!(
            &event.event_type,
            InputEventType::PointerDown | InputEventType::PointerMove | InputEventType::PointerUp
        ) {
            return self.empty_event_packet(&event);
        }

        let page_point = self.to_page_point(&event);
        let eraser = EraserEngine {
            radius: (self.current_style.width.max(12.0)) / 2.0,
        };
        let eraser_centers = self.eraser_centers_for_event(&event, page_point, eraser.radius);
        if eraser_centers.is_empty() {
            return self.empty_event_packet(&event);
        }
        let Some(page) = self.current_document.get_page(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        let hit_strokes: Vec<Stroke> = eraser
            .hit_strokes_along_path(page, &eraser_centers)
            .into_iter()
            .cloned()
            .collect();
        if hit_strokes.is_empty() {
            return self.empty_event_packet(&event);
        }

        if matches!(event.eraser_mode, EraserMode::Stroke) {
            return self.handle_stroke_eraser_event(event, hit_strokes);
        }

        let mut deleted_ids = Vec::new();
        let mut dirty_rects = Vec::new();
        let mut replacement_strokes = Vec::new();
        let mut commands = Vec::new();

        for original in hit_strokes {
            let erase_radius = eraser.radius + original.style.width * 0.5;
            let Some(replacements) =
                split_stroke_at_eraser_contacts(&original, &eraser_centers, erase_radius)
            else {
                continue;
            };
            deleted_ids.push(original.stroke_id.clone());
            dirty_rects.push(original.bounding_box);
            replacement_strokes.extend(replacements.clone());
            commands.push(Command::ReplaceStroke {
                page_id: event.page_id.clone(),
                original,
                replacements,
            });
        }

        if commands.is_empty() {
            return self.empty_event_packet(&event);
        }

        let Some(page_mut) = self.current_document.get_page_mut(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        for command in &commands {
            if let Command::ReplaceStroke {
                original,
                replacements,
                ..
            } = command
            {
                page_mut.replace_stroke(&original.stroke_id, replacements.clone());
                self.render_cache.remove(&original.stroke_id);
                // ponytail: inline, not cache_upsert — page_mut still borrows the
                // document here, so a &mut self helper call would not borrow-check.
                for replacement in replacements {
                    self.render_cache
                        .upsert(RenderItem::from_stroke(replacement, false));
                }
            }
        }

        let command = if commands.len() == 1 {
            commands.remove(0)
        } else {
            Command::Batch { commands }
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, event.timestamp);

        RenderPacket::replacement(
            event.page_id,
            deleted_ids,
            &replacement_strokes,
            dirty_rects,
            self.bump_revision(),
        )
    }

    fn handle_stroke_eraser_event(
        &mut self,
        event: InputEvent,
        hit_strokes: Vec<Stroke>,
    ) -> RenderPacket {
        if hit_strokes.is_empty() {
            return self.empty_event_packet(&event);
        }

        let deleted_ids: Vec<String> = hit_strokes
            .iter()
            .map(|stroke| stroke.stroke_id.clone())
            .collect();
        let dirty_rects: Vec<Rect> = hit_strokes
            .iter()
            .map(|stroke| stroke.bounding_box)
            .collect();

        let Some(page_mut) = self.current_document.get_page_mut(&event.page_id) else {
            return self.empty_event_packet(&event);
        };
        // Record each stroke's current index before removal so undo can restore z-order.
        let indices: Vec<usize> = deleted_ids
            .iter()
            .map(|id| {
                page_mut
                    .strokes
                    .iter()
                    .position(|stroke| &stroke.stroke_id == id)
                    .unwrap_or(usize::MAX)
            })
            .collect();
        page_mut.remove_strokes_by_ids(&deleted_ids);
        for stroke_id in &deleted_ids {
            self.render_cache.remove(stroke_id);
        }

        let command = Command::DeleteStroke {
            page_id: event.page_id.clone(),
            strokes: hit_strokes,
            indices,
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, event.timestamp);

        RenderPacket::deletion(
            event.page_id,
            deleted_ids,
            dirty_rects,
            self.bump_revision(),
        )
    }

    fn handle_shape_event(&mut self, event: InputEvent) -> RenderPacket {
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

    fn handle_text_event(&mut self, event: InputEvent) -> RenderPacket {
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

    fn handle_lasso_event(&mut self, event: InputEvent) -> RenderPacket {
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
                self.active_stroke_builder = Some(builder);
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
            }
            InputEventType::PointerMove => {
                let Some(builder) = self.active_stroke_builder.as_mut() else {
                    return self.empty_event_packet(&event);
                };
                builder.add_point(stroke_point);
                let preview = builder.build_preview();
                RenderPacket::from_stroke(&preview, true, self.bump_revision())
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
