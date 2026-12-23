use super::WritingEngine;
use crate::history::command::Command;
use crate::render::render_packet::RenderPacket;
use crate::storage::document_data::pdf_text_result;
use crate::storage::page_data::PageData;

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

    /// The revision of the last render packet. Unchanged revision = no
    /// packet-producing edit since; the host uses it to hand a preview's
    /// tessellation back to the live strokes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn add_page(
        &mut self,
        page_id: impl Into<String>,
        width: f32,
        height: f32,
    ) -> RenderPacket {
        let page_id = page_id.into();
        let is_new = !self
            .current_document
            .pages
            .iter()
            .any(|page| page.page_id == page_id);
        let was_deleted = self
            .current_document
            .pages
            .iter()
            .find(|page| page.page_id == page_id)
            .is_some_and(|page| page.is_deleted);
        self.current_document.ensure_page(&page_id, width, height);
        let previous_page_id = std::mem::replace(&mut self.current_page_id, page_id.clone());
        // Reviving a soft-deleted id through `ensure_page` is a restore and is
        // recorded as one, so history never holds a stale DeletePage.
        if is_new {
            self.record_add_page(&page_id, previous_page_id);
        } else if was_deleted {
            self.undo_redo_manager.record(Command::RestorePage {
                page_id: page_id.clone(),
            });
        }
        RenderPacket::full_page(page_id, &[], self.bump_revision())
    }

    /// `add_page` for a host that knows which page is on screen: undo goes back
    /// there. Scrolling moves no engine state, so `current_page_id` may still be
    /// wherever the pen last touched.
    pub fn add_page_viewing(
        &mut self,
        page_id: impl Into<String>,
        width: f32,
        height: f32,
        viewed_page_id: Option<&str>,
    ) -> RenderPacket {
        if let Some(viewed) = viewed_page_id.filter(|id| self.current_document.get_page(id).is_some()) {
            self.current_page_id = viewed.to_string();
        }
        self.add_page(page_id, width, height)
    }

    /// Snapshot a just-created page into history. Must be called after the page
    /// is at its final position.
    pub(super) fn record_add_page(&mut self, page_id: &str, previous_page_id: String) {
        let Some(visible_index) = self.visible_index_of(page_id) else {
            return;
        };
        let Some(snapshot) = self.current_document.get_page(page_id).cloned() else {
            return;
        };
        self.undo_redo_manager.record(Command::AddPage {
            page_id: page_id.to_string(),
            visible_index,
            snapshot: Box::new(snapshot),
            previous_page_id: Some(previous_page_id),
        });
    }

    /// 0-based index among non-deleted pages, None for unknown/deleted ids.
    pub(super) fn visible_index_of(&self, page_id: &str) -> Option<usize> {
        let position = self
            .current_document
            .pages
            .iter()
            .position(|page| page.page_id == page_id && !page.is_deleted)?;
        Some(
            self.current_document.pages[..position]
                .iter()
                .filter(|page| !page.is_deleted)
                .count(),
        )
    }

    /// Physically remove a page (any state). Used only by AddPage undo — user
    /// deletes are soft. Moves the current page off the removed one.
    pub(super) fn remove_page_hard(&mut self, page_id: &str) -> bool {
        let Some(position) = self
            .current_document
            .pages
            .iter()
            .position(|page| page.page_id == page_id)
        else {
            return false;
        };
        self.current_document.pages.remove(position);
        if self.current_page_id == page_id {
            self.settle_current_page_at(position);
        }
        true
    }

    /// Re-insert a snapshot at a visible index (AddPage redo). No-op if the id
    /// already exists, keeping the "page_id is unique" invariant.
    pub(super) fn insert_snapshot(&mut self, snapshot: &PageData, visible_index: usize) {
        if self
            .current_document
            .pages
            .iter()
            .any(|page| page.page_id == snapshot.page_id)
        {
            return;
        }
        self.current_document.pages.push(snapshot.clone());
        self.move_page(&snapshot.page_id, visible_index);
    }

    /// Move `current_page_id` to a neighbouring visible page when it no longer
    /// resolves, so deleting or un-adding a page stays near where the user was.
    pub(super) fn settle_current_page(&mut self) {
        if self.current_document.get_page(&self.current_page_id).is_some() {
            return;
        }
        let position = self
            .current_document
            .pages
            .iter()
            .position(|page| page.page_id == self.current_page_id)
            .unwrap_or(0);
        self.settle_current_page_at(position);
    }

    /// The nearest visible page before physical slot `position`, else the first
    /// visible one from it on.
    pub(super) fn settle_current_page_at(&mut self, position: usize) {
        let pages = &self.current_document.pages;
        let position = position.min(pages.len());
        self.current_page_id = pages[..position]
            .iter()
            .rev()
            .chain(&pages[position..])
            .find(|page| !page.is_deleted)
            .map(|page| page.page_id.clone())
            .unwrap_or_else(|| "page_001".to_string());
    }

    pub fn set_current_page(&mut self, page_id: &str) -> RenderPacket {
        let Some(page) = self.current_document.get_page(page_id) else {
            return self.empty_current_page_packet();
        };
        self.current_page_id = page_id.to_string();
        // Inline, not bump_revision(): `page` still borrows current_document.
        self.revision = self.revision.saturating_add(1);
        let revision = self.revision;
        RenderPacket::full_page_of(page, revision)
    }

    /// Blank page right after `after_page_id` (visible order); `None` = first.
    /// Unknown/deleted `after` appends. Refuses an id that already exists (the
    /// host mints fresh ids; reviving is `add_page`'s job).
    pub fn insert_page_after(
        &mut self,
        after_page_id: Option<&str>,
        page_id: &str,
        width: f32,
        height: f32,
    ) -> Option<RenderPacket> {
        if self.current_document.pages.iter().any(|page| page.page_id == page_id) {
            return None;
        }
        // The page the user acted on, which undo goes back to.
        let neighbour = match after_page_id {
            None => self.current_document.pages.iter().find(|page| !page.is_deleted),
            Some(after) => self.current_document.get_page(after),
        }
        .map(|page| page.page_id.clone());
        let target = match after_page_id {
            None => 0,
            Some(after) => match self.visible_index_of(after) {
                Some(index) => index + 1,
                None => usize::MAX, // past the end → move_page appends
            },
        };
        self.current_document
            .pages
            .push(PageData::new(page_id.to_string(), width, height));
        self.move_page(page_id, target);
        let current = std::mem::replace(&mut self.current_page_id, page_id.to_string());
        self.record_add_page(page_id, neighbour.unwrap_or(current));
        Some(RenderPacket::full_page(page_id.to_string(), &[], self.bump_revision()))
    }

    /// Deep copy of a visible page placed right after it. Content, template,
    /// pdf:// marker, size and rotation ride along (see `PageData::cloned_as`).
    pub fn duplicate_page(&mut self, source_page_id: &str, new_page_id: &str) -> Option<RenderPacket> {
        if self.current_document.pages.iter().any(|page| page.page_id == new_page_id) {
            return None;
        }
        let source_index = self.visible_index_of(source_page_id)?;
        let copy = self.current_document.get_page(source_page_id)?.cloned_as(new_page_id);
        // Nothing else will index the copy: its pdf_text counts as already read.
        if let Some(text) = copy.pdf_text.as_deref().map(str::trim).filter(|text| !text.is_empty()) {
            self.search_index.apply_ocr_result(pdf_text_result(&copy, text));
        }
        self.current_document.pages.push(copy);
        self.move_page(new_page_id, source_index + 1);
        self.record_add_page(new_page_id, source_page_id.to_string());
        // set_current_page selects the copy and returns its full-page packet.
        Some(self.set_current_page(new_page_id))
    }

    /// Soft delete several pages as ONE history entry (grid multi-select).
    /// Returns how many were actually deleted; unknown/already-deleted ids skip.
    pub fn soft_delete_pages(&mut self, page_ids: &[String]) -> usize {
        let mut commands = Vec::new();
        for page_id in page_ids {
            if self.mark_page_deleted(page_id) {
                commands.push(Command::DeletePage {
                    page_id: page_id.clone(),
                });
            }
        }
        let count = commands.len();
        self.undo_redo_manager.record_all(commands);
        count
    }

    /// One quarter turn, clockwise or counter-clockwise (= three clockwise turns),
    /// recorded as a single history entry. Unknown/deleted ids → None.
    pub fn rotate_page(&mut self, page_id: &str, clockwise: bool) -> Option<RenderPacket> {
        let quarter_turns: u8 = if clockwise { 1 } else { 3 };
        self.turn_page(page_id, quarter_turns)?;
        self.undo_redo_manager.record(Command::RotatePage {
            page_id: page_id.to_string(),
            quarter_turns,
        });
        Some(self.render_page(page_id))
    }

    /// `quarter_turns` unrecorded clockwise turns; shared by rotate_page and undo/redo.
    pub(super) fn turn_page(&mut self, page_id: &str, quarter_turns: u8) -> Option<()> {
        let page = self.current_document.get_page_mut(page_id)?;
        for _ in 0..(quarter_turns % 4) {
            page.rotate_clockwise();
        }
        Some(())
    }

    /// The flag flip behind `soft_delete_pages` (flag only, slot kept),
    /// unrecorded — shared with redo.
    pub(super) fn mark_page_deleted(&mut self, page_id: &str) -> bool {
        let deleted = self
            .current_document
            .pages
            .iter_mut()
            .find(|page| page.page_id == page_id && !page.is_deleted)
            .map(|page| {
                page.is_deleted = true;
                true
            })
            .unwrap_or(false);
        if deleted {
            self.settle_current_page();
        }
        deleted
    }

    /// Mirror of `soft_delete_pages`: flips the flag back without moving the
    /// page, so its position among ALL pages — and therefore the physical PDF
    /// page mapping — is preserved. Returns false for unknown ids and for
    /// pages that are not deleted, which makes repeated restores safe.
    pub fn restore_page(&mut self, page_id: &str) -> bool {
        let restored = self.mark_page_restored(page_id);
        if restored {
            self.undo_redo_manager.record(Command::RestorePage {
                page_id: page_id.to_string(),
            });
        }
        restored
    }

    /// The flag flip behind `restore_page`, unrecorded — shared with undo/redo.
    pub(super) fn mark_page_restored(&mut self, page_id: &str) -> bool {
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
        let from_position = self.current_document.pages.iter().position(|page| page.page_id == page_id);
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
                        from_position,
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
        // Landing where it already was must not hop over soft-deleted neighbours.
        if to_visible == from_visible {
            insert_at = source;
        }
        self.current_document.pages.insert(insert_at, page);
        Some((from_visible, to_visible))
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
        // Inline, not bump_revision(): `page` still borrows current_document.
        self.revision = self.revision.saturating_add(1);
        let revision = self.revision;
        RenderPacket::full_page_of(page, revision)
    }
}
