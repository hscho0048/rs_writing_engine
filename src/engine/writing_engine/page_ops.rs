use super::WritingEngine;
use crate::history::command::Command;
use crate::render::render_packet::RenderPacket;

impl WritingEngine {
    pub(super) fn empty_current_page_packet(&self) -> RenderPacket {
        self.empty_packet(self.current_page_id.clone())
    }

    pub(super) fn empty_packet(&self, page_id: impl Into<String>) -> RenderPacket {
        RenderPacket::empty(page_id, self.revision)
    }

    pub(super) fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.saturating_add(1);
        self.revision
    }

    pub fn add_page(
        &mut self,
        page_id: impl Into<String>,
        width: f32,
        height: f32,
    ) -> RenderPacket {
        let page_id = page_id.into();
        self.current_document.ensure_page(&page_id, width, height);
        self.current_page_id = page_id.clone();
        RenderPacket::full_page(page_id, &[], self.bump_revision())
    }

    pub fn set_current_page(&mut self, page_id: &str) -> RenderPacket {
        let Some(page) = self.current_document.get_page(page_id) else {
            return self.empty_current_page_packet();
        };
        self.current_page_id = page_id.to_string();
        self.revision = self.revision.saturating_add(1);
        let revision = self.revision;
        RenderPacket::full_page(page_id.to_string(), &page.strokes, revision)
    }

    pub fn soft_delete_page(&mut self, page_id: &str) -> bool {
        let deleted = self
            .current_document
            .pages
            .iter_mut()
            .find(|page| page.page_id == page_id)
            .map(|page| {
                page.is_deleted = true;
                true
            })
            .unwrap_or(false);
        if deleted && self.current_page_id == page_id {
            self.current_page_id = self
                .current_document
                .pages
                .iter()
                .find(|page| !page.is_deleted)
                .map(|page| page.page_id.clone())
                .unwrap_or_else(|| "page_001".to_string());
        }
        deleted
    }

    /// Mirror of `soft_delete_page`: flips the flag back without moving the
    /// page, so its position among ALL pages — and therefore the physical PDF
    /// page mapping — is preserved. Returns false for unknown ids and for
    /// pages that are not deleted, which makes repeated restores safe.
    pub fn restore_page(&mut self, page_id: &str) -> bool {
        self.current_document
            .pages
            .iter_mut()
            .find(|page| page.page_id == page_id && page.is_deleted)
            .map(|page| {
                page.is_deleted = false;
                true
            })
            .unwrap_or(false)
    }

    /// Moves a (non-deleted) page to a new position. `to_index` is 0-based over the
    /// VISIBLE (non-deleted) pages — the same ordering the UI shows. Every per-page
    /// asset (strokes, annotations, template, pdf_text, size, rotation) lives on the
    /// `PageData` and is keyed by `page_id`, so moving the Vec element carries it all.
    /// `current_page_id` is a page id, so selection is identity-stable and untouched.
    /// Unknown or deleted pages return false. Successful moves are undoable; no-op
    /// moves do not create history entries.
    pub fn reorder_page(&mut self, page_id: &str, to_index: usize) -> bool {
        match self.move_page(page_id, to_index) {
            // Record with the LANDED visible index so redo lands exactly where the
            // original move did (even when `to_index` ran past the last page). A no-op
            // move (from == to) succeeds but records nothing, so it neither adds a dead
            // undo entry nor wipes the redo stack.
            Some((from_index, to_index)) => {
                if from_index != to_index {
                    self.undo_redo_manager.record(Command::ReorderPage {
                        page_id: page_id.to_string(),
                        from_index,
                        to_index,
                    });
                }
                true
            }
            None => false,
        }
    }

    /// Moves a non-deleted page to a new VISIBLE position (0-based over non-deleted
    /// pages, the ordering the UI shows). Returns (from_visible, to_visible) — the
    /// page's visible index before the move and the index it landed at — or None for
    /// an unknown/deleted id. Pure Vec move that records NOTHING; `reorder_page` and
    /// the undo/redo arms own history. All per-page assets ride on `PageData` keyed by
    /// `page_id`, so the move carries strokes/templates/pdf marker intact.
    pub(super) fn move_page(&mut self, page_id: &str, to_index: usize) -> Option<(usize, usize)> {
        let source = self
            .current_document
            .pages
            .iter()
            .position(|page| page.page_id == page_id && !page.is_deleted)?;
        let from_visible = self.current_document.pages[..source]
            .iter()
            .filter(|page| !page.is_deleted)
            .count();
        let page = self.current_document.pages.remove(source);
        // Translate the visible-order target into a Vec insertion index, walking past
        // soft-deleted pages which keep their physical slots. Past the last visible
        // page, insert at the end. `to_visible` is the count of visible pages before
        // the insertion point = the visible index the page lands at.
        let mut to_visible = 0;
        let mut insert_at = self.current_document.pages.len();
        for (index, candidate) in self.current_document.pages.iter().enumerate() {
            if candidate.is_deleted {
                continue;
            }
            if to_visible == to_index {
                insert_at = index;
                break;
            }
            to_visible += 1;
        }
        self.current_document.pages.insert(insert_at, page);
        Some((from_visible, to_visible))
    }

    pub fn render_current_page(&mut self) -> RenderPacket {
        let Some(page) = self.current_document.get_page(&self.current_page_id) else {
            return self.empty_current_page_packet();
        };
        let page_id = self.current_page_id.clone();
        self.revision = self.revision.saturating_add(1);
        let revision = self.revision;
        RenderPacket::full_page(page_id, &page.strokes, revision)
    }

    /// Renders an arbitrary page WITHOUT changing the current page. Use this for
    /// read-only rendering so displaying a page can't silently move navigation
    /// state (unlike `set_current_page`).
    pub fn render_page(&mut self, page_id: &str) -> RenderPacket {
        let Some(page) = self.current_document.get_page(page_id) else {
            // Stamp the empty packet with the REQUESTED page id, not the current
            // page. Rendering is decoupled from selection, so a miss must not leak
            // the current page's identity into another page's render slot.
            return self.empty_packet(page_id.to_string());
        };
        self.revision = self.revision.saturating_add(1);
        let revision = self.revision;
        RenderPacket::full_page(page_id.to_string(), &page.strokes, revision)
    }
}
