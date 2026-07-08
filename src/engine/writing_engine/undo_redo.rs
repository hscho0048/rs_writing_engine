impl WritingEngine {
    fn commit_stroke(&mut self, stroke: Stroke, timestamp: u64) -> RenderPacket {
        let page_id = stroke.page_id.clone();
        self.current_document
            .ensure_page(&page_id, 1080.0, 1920.0)
            .add_stroke(stroke.clone());

        let item = RenderItem::from_stroke(&stroke, false);
        self.render_cache.upsert(item);

        let command = Command::AddStroke {
            page_id: page_id.clone(),
            stroke: stroke.clone(),
        };
        self.undo_redo_manager.record(command.clone());
        self.operation_log.push(command, timestamp);

        RenderPacket::from_stroke(&stroke, false, self.bump_revision())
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
        self.render_cache
            .upsert(RenderItem::from_stroke(&updated, false));
        RenderPacket::from_stroke(&updated, false, self.bump_revision())
    }

    fn apply_undo(&mut self, command: &Command) -> RenderPacket {
        match command {
            Command::Batch { commands } => {
                let mut packet = self.empty_current_page_packet();
                for command in commands.iter().rev() {
                    let next_packet = self.apply_undo(command);
                    Self::merge_render_packet(&mut packet, next_packet);
                }
                packet
            }
            Command::AddStroke { page_id, stroke } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.remove_stroke(&stroke.stroke_id);
                    page.selected_stroke_ids
                        .retain(|stroke_id| stroke_id != &stroke.stroke_id);
                }
                self.render_cache.remove(&stroke.stroke_id);
                RenderPacket::deletion(
                    page_id.clone(),
                    vec![stroke.stroke_id.clone()],
                    vec![stroke.bounding_box],
                    self.bump_revision(),
                )
            }
            Command::DeleteStroke {
                page_id,
                strokes,
                indices,
            }
            | Command::ClearPage {
                page_id,
                strokes,
                indices,
            } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    // Restore each stroke at its original index (ascending) so the
                    // z-order matches the pre-delete state instead of jumping to the top.
                    let mut restorable: Vec<(usize, Stroke)> = strokes
                        .iter()
                        .enumerate()
                        .map(|(i, stroke)| {
                            (
                                indices.get(i).copied().unwrap_or(usize::MAX),
                                stroke.clone(),
                            )
                        })
                        .collect();
                    restorable.sort_by_key(|(index, _)| *index);
                    for (index, stroke) in restorable {
                        page.insert_stroke_at(index, stroke);
                    }
                }
                self.cache_upsert(strokes);
                RenderPacket::from_strokes(page_id.clone(), strokes, false, self.bump_revision())
            }
            Command::ReplaceStroke {
                page_id,
                original,
                replacements,
            } => {
                let replacement_ids: Vec<String> = replacements
                    .iter()
                    .map(|stroke| stroke.stroke_id.clone())
                    .collect();
                let mut dirty_rects: Vec<Rect> = replacements
                    .iter()
                    .map(|stroke| stroke.bounding_box)
                    .collect();
                dirty_rects.push(original.bounding_box);
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    // Restore the original at the position the replacements occupied,
                    // preserving z-order (forward replace_stroke inserts there too).
                    let insert_at = page
                        .strokes
                        .iter()
                        .position(|stroke| replacement_ids.contains(&stroke.stroke_id));
                    page.remove_strokes_by_ids(&replacement_ids);
                    match insert_at {
                        Some(index) => page.insert_stroke_at(index, original.clone()),
                        None => page.add_stroke(original.clone()),
                    }
                }
                self.cache_remove(&replacement_ids);
                self.render_cache
                    .upsert(RenderItem::from_stroke(original, false));
                RenderPacket::replacement(
                    page_id.clone(),
                    replacement_ids,
                    std::slice::from_ref(original),
                    dirty_rects,
                    self.bump_revision(),
                )
            }
            Command::UpdateStroke {
                page_id,
                before,
                after,
            } => {
                let selected_stroke_ids =
                    if let Some(page) = self.current_document.get_page_mut(page_id) {
                        page.replace_stroke(&after.stroke_id, vec![before.clone()]);
                        page.selected_stroke_ids.clone()
                    } else {
                        Vec::new()
                    };
                self.render_cache.remove(&after.stroke_id);
                self.render_cache
                    .upsert(RenderItem::from_stroke(before, false));
                RenderPacket::updates(
                    page_id.clone(),
                    std::slice::from_ref(before),
                    vec![after.bounding_box, before.bounding_box],
                    selected_stroke_ids,
                    self.bump_revision(),
                )
            }
            _ => self.empty_current_page_packet(),
        }
    }

    fn apply_redo(&mut self, command: &Command) -> RenderPacket {
        match command {
            Command::Batch { commands } => {
                let mut packet = self.empty_current_page_packet();
                for command in commands {
                    let next_packet = self.apply_redo(command);
                    Self::merge_render_packet(&mut packet, next_packet);
                }
                packet
            }
            Command::AddStroke { page_id, stroke } => {
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.add_stroke(stroke.clone());
                }
                self.render_cache
                    .upsert(RenderItem::from_stroke(stroke, false));
                RenderPacket::from_stroke(stroke, false, self.bump_revision())
            }
            Command::DeleteStroke {
                page_id, strokes, ..
            }
            | Command::ClearPage {
                page_id, strokes, ..
            } => {
                let ids: Vec<String> = strokes
                    .iter()
                    .map(|stroke| stroke.stroke_id.clone())
                    .collect();
                let rects: Vec<Rect> = strokes.iter().map(|stroke| stroke.bounding_box).collect();
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.remove_strokes_by_ids(&ids);
                }
                self.cache_remove(&ids);
                RenderPacket::deletion(page_id.clone(), ids, rects, self.bump_revision())
            }
            Command::ReplaceStroke {
                page_id,
                original,
                replacements,
            } => {
                let mut dirty_rects = vec![original.bounding_box];
                dirty_rects.extend(replacements.iter().map(|stroke| stroke.bounding_box));
                if let Some(page) = self.current_document.get_page_mut(page_id) {
                    page.replace_stroke(&original.stroke_id, replacements.clone());
                }
                self.render_cache.remove(&original.stroke_id);
                self.cache_upsert(replacements);
                RenderPacket::replacement(
                    page_id.clone(),
                    vec![original.stroke_id.clone()],
                    replacements,
                    dirty_rects,
                    self.bump_revision(),
                )
            }
            Command::UpdateStroke {
                page_id,
                before,
                after,
            } => {
                let selected_stroke_ids =
                    if let Some(page) = self.current_document.get_page_mut(page_id) {
                        page.replace_stroke(&before.stroke_id, vec![after.clone()]);
                        page.selected_stroke_ids.clone()
                    } else {
                        Vec::new()
                    };
                self.render_cache.remove(&before.stroke_id);
                self.render_cache
                    .upsert(RenderItem::from_stroke(after, false));
                RenderPacket::updates(
                    page_id.clone(),
                    std::slice::from_ref(after),
                    vec![before.bounding_box, after.bounding_box],
                    selected_stroke_ids,
                    self.bump_revision(),
                )
            }
            _ => self.empty_current_page_packet(),
        }
    }

}
