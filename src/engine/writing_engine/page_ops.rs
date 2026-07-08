impl WritingEngine {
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
        let strokes = page.strokes.clone();
        self.current_page_id = page_id.to_string();
        let revision = self.bump_revision();
        RenderPacket::full_page(page_id.to_string(), &strokes, revision)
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

    pub fn render_current_page(&mut self) -> RenderPacket {
        let Some(page) = self.current_document.get_page(&self.current_page_id) else {
            return self.empty_current_page_packet();
        };
        let page_id = self.current_page_id.clone();
        let strokes = page.strokes.clone();
        let revision = self.bump_revision();
        RenderPacket::full_page(page_id, &strokes, revision)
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
        let strokes = page.strokes.clone();
        let revision = self.bump_revision();
        RenderPacket::full_page(page_id.to_string(), &strokes, revision)
    }
}
