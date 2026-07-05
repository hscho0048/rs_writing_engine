use serde::{Deserialize, Serialize};

use super::page_data::PageData;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocumentData {
    pub document_id: String,
    pub title: String,
    pub pages: Vec<PageData>,
    pub created_at: u64,
    pub updated_at: u64,
    pub storage_version: String,
    pub source_pdf_id: Option<String>,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub is_archived: bool,
}

impl DocumentData {
    pub fn new(
        document_id: impl Into<String>,
        title: impl Into<String>,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            document_id: document_id.into(),
            title: title.into(),
            pages: vec![PageData::new("page_001", width, height)],
            created_at: 0,
            updated_at: 0,
            storage_version: "1.0.0".to_string(),
            source_pdf_id: None,
            folder_id: None,
            is_favorite: false,
            is_archived: false,
        }
    }

    pub fn get_page(&self, page_id: &str) -> Option<&PageData> {
        self.pages
            .iter()
            .find(|page| page.page_id == page_id && !page.is_deleted)
    }

    pub fn get_page_mut(&mut self, page_id: &str) -> Option<&mut PageData> {
        self.pages
            .iter_mut()
            .find(|page| page.page_id == page_id && !page.is_deleted)
    }

    pub fn ensure_page(&mut self, page_id: &str, width: f32, height: f32) -> &mut PageData {
        // Look at ALL pages, including soft-deleted ones. `get_page`/`get_page_mut`
        // hide deleted pages, so checking through them would push a SECOND page with
        // the same id, breaking the "page_id is unique" invariant. If a soft-deleted
        // page with this id exists, revive it instead of duplicating it.
        if let Some(index) = self.pages.iter().position(|page| page.page_id == page_id) {
            self.pages[index].is_deleted = false;
            return &mut self.pages[index];
        }
        self.pages
            .push(PageData::new(page_id.to_string(), width, height));
        self.pages.last_mut().expect("page just pushed")
    }
}
