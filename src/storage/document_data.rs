use serde::{Deserialize, Serialize};

use super::page_data::PageData;
use crate::search::handwriting_index::HandwritingIndexEntry;

/// Metadata for one locally stored audio recording linked to this document.
/// Audio bytes live in app storage on disk; the document JSON holds metadata
/// only, so documents stay small.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioRecording {
    pub recording_id: String,
    pub document_id: String,
    /// User-editable display name. `serde(default)` keeps recordings saved
    /// before rename support loading (they deserialize as an empty title).
    #[serde(default)]
    pub title: String,
    /// Internal storage file name; never renamed by a title change.
    pub file_name: String,
    pub mime_type: String,
    pub created_at: u64,
    pub started_at_unix_ms: u64,
    pub duration_ms: u64,
}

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
    /// Audio recordings linked to this document. `serde(default)` keeps
    /// pre-audio documents loading unchanged.
    #[serde(default)]
    pub audio_recordings: Vec<AudioRecording>,
    /// Which PDF text reader filled the pages' `pdf_text` (see
    /// `PDF_TEXT_READER`): pages a weaker reader left empty are read again
    /// once. Omitted while 0 so notes without a PDF serialize as before.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub pdf_text_reader: u32,
    /// The document's search index, mirrored here so OCR text survives a restart:
    /// the engine's live `SearchIndex` is memory-only, and only what `DocumentData`
    /// carries reaches disk. `serde(default)` keeps documents saved before this
    /// field loading with an empty index, exactly as they behaved before.
    #[serde(default)]
    pub search_blocks: Vec<HandwritingIndexEntry>,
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
            audio_recordings: Vec::new(),
            pdf_text_reader: 0,
            search_blocks: Vec::new(),
        }
    }

    /// Insert or replace a recording by `recording_id`. Keeps at most one entry
    /// per id so re-saving the same recording never duplicates it.
    pub fn upsert_audio_recording(&mut self, recording: AudioRecording) {
        self.audio_recordings
            .retain(|entry| entry.recording_id != recording.recording_id);
        self.audio_recordings.push(recording);
    }

    /// Update only the display title of a recording. Returns whether a matching
    /// recording existed. Never touches the stored file or audio bytes.
    pub fn rename_audio_recording(&mut self, recording_id: &str, title: impl Into<String>) -> bool {
        if let Some(recording) = self
            .audio_recordings
            .iter_mut()
            .find(|entry| entry.recording_id == recording_id)
        {
            recording.title = title.into();
            true
        } else {
            false
        }
    }

    /// Remove a recording's metadata, returning it so the caller can delete the
    /// matching file. Strokes referencing it are intentionally left untouched.
    pub fn remove_audio_recording(&mut self, recording_id: &str) -> Option<AudioRecording> {
        let index = self
            .audio_recordings
            .iter()
            .position(|entry| entry.recording_id == recording_id)?;
        Some(self.audio_recordings.remove(index))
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

fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

/// The current PDF text reader. 1 = font-aware (ToUnicode maps through lopdf);
/// 0 = the byte scanner, which left Korean pages empty or garbled.
pub const PDF_TEXT_READER: u32 = 1;
