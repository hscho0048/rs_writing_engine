use crate::storage::document_data::DocumentData;
use crate::storage::page_data::PageData;

pub struct DocumentEngine;

impl DocumentEngine {
    pub fn add_page(document: &mut DocumentData, page: PageData) {
        document.pages.push(page);
    }

    pub fn soft_delete_page(document: &mut DocumentData, page_id: &str) -> bool {
        if let Some(page) = document
            .pages
            .iter_mut()
            .find(|page| page.page_id == page_id)
        {
            page.is_deleted = true;
            return true;
        }
        false
    }
}
