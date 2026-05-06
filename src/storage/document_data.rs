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
        if self.get_page(page_id).is_none() {
            self.pages
                .push(PageData::new(page_id.to_string(), width, height));
        }
        self.get_page_mut(page_id)
            .expect("page inserted or already exists")
    }
}
