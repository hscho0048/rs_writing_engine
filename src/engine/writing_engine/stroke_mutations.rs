use super::WritingEngine;
use crate::history::command::Command;
use crate::render::render_item::RenderItem;
use crate::render::render_packet::RenderPacket;
use crate::stroke::stroke::Stroke;

impl WritingEngine {
    pub(super) fn commit_stroke(&mut self, stroke: Stroke, timestamp: u64) -> RenderPacket {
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
}
