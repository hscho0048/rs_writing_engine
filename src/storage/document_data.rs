use serde::{Deserialize, Serialize};

use std::collections::HashMap;

use super::page_data::PageData;
use crate::geometry::Rect;
use crate::pdf::pdf_text::looks_garbled;
use crate::search::ocr_result::OcrResult;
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
            storage_version: STORAGE_VERSION.to_string(),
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

/// Version of the saved note format. Raise it whenever a persisted field is
/// added: a build that does not know a field drops it on its next save, so it
/// must refuse the note instead (`is_newer_storage_version`). A loaded note
/// keeps the string from its file, so the save path writes this one.
pub const STORAGE_VERSION: &str = "1.0.0";

/// Whether a note saved as `version` comes from a newer build than this one.
/// Parts that are missing or not numbers count as 0.
pub fn is_newer_storage_version(version: &str) -> bool {
    fn parts(version: &str) -> [u32; 3] {
        let mut numbers = version.split('.').map(|part| part.parse().unwrap_or(0));
        std::array::from_fn(|_| numbers.next().unwrap_or(0))
    }
    parts(version) > parts(STORAGE_VERSION)
}

/// The current PDF text reader. 3 = pdf.js with its CMaps and decoders loaded;
/// 2 = pdf.js without them, which left some Korean and scanned pages empty, laid
/// out by position (plan §11.11); 1 = lopdf in Rust, which lost most word gaps;
/// 0 = the byte scanner, which left Korean pages empty or garbled. Text stored
/// by an older reader is read again once (`DocumentData::store_pdf_text`).
pub const PDF_TEXT_READER: u32 = 3;

/// Block id of the per-page search entry derived from a page's PDF text.
/// Derived on load, never persisted (`WritingEngine::from_document`).
pub const PDF_TEXT_BLOCK_ID: &str = "pdf_text";

impl DocumentData {
    /// Source-PDF page numbers (1-based, `PageData::source_pdf_page`) whose
    /// text the host should read: pages never read, and every page while the
    /// note's text is from an older reader (until the first store, see
    /// `store_pdf_text`). Sorted, no repeats. Empty for a note without PDF
    /// pages or with nothing left to read.
    pub fn pdf_pages_to_read(&self) -> Vec<u32> {
        let mut pages: Vec<u32> = self
            .pages
            .iter()
            .filter(|page| page.pdf_text.is_none() || self.pdf_text_reader < PDF_TEXT_READER)
            .filter_map(PageData::source_pdf_page)
            .collect();
        pages.sort_unstable();
        pages.dedup();
        pages
    }

    /// Stores the text the host read for source pages (`texts`: page number ->
    /// text) on every page still to read that shows one of them; others are
    /// left alone. Junk text (`looks_garbled`) is stored as `""`: read,
    /// nothing there. Returns the search-index update of each page written:
    /// its text, or an empty tombstone that drops what was indexed before.
    ///
    /// The first store into a note an older reader read stamps it with the
    /// current reader and turns every other source page back to unread
    /// (`None`), so reading goes on in batches and across opens from where it
    /// stopped, and a page pdf.js cannot read is the only one read again (plan
    /// §11.12 #2). The price: those pages' old text leaves search until they
    /// are read again.
    pub fn store_pdf_text(&mut self, texts: &HashMap<u32, String>) -> Vec<OcrResult> {
        let mut results = Vec::new();
        if texts.is_empty() {
            return results;
        }
        if self.pdf_text_reader < PDF_TEXT_READER {
            self.pdf_text_reader = PDF_TEXT_READER;
            for page in self.pages.iter_mut().filter(|page| page.source_pdf_page().is_some()) {
                if page.pdf_text.take().is_some_and(|old| !old.trim().is_empty()) {
                    results.push(pdf_text_result(page, ""));
                }
            }
        }
        for page in self.pages.iter_mut().filter(|page| page.pdf_text.is_none()) {
            let Some(text) = page.source_pdf_page().and_then(|number| texts.get(&number)) else {
                continue;
            };
            let text = Some(text.trim()).filter(|text| !looks_garbled(text)).unwrap_or_default();
            // A page emptied above and read now has one update: its new text.
            results.retain(|result| result.page_id != page.page_id);
            results.push(pdf_text_result(page, text));
            page.pdf_text = Some(text.to_string());
        }
        results
    }
}

pub(crate) fn pdf_text_result(page: &PageData, text: &str) -> OcrResult {
    OcrResult {
        page_id: page.page_id.clone(),
        block_id: PDF_TEXT_BLOCK_ID.to_string(),
        text: text.to_string(),
        confidence: 1.0,
        bbox: Rect::new(0.0, 0.0, page.width, page.height),
        stroke_ids: Vec::new(),
    }
}

impl PageData {
    /// The 1-based source-PDF page this page shows (`pdf://<id>#page=N`, set at
    /// import); `None` for pages the user added.
    pub fn source_pdf_page(&self) -> Option<u32> {
        let background = self.background.as_deref()?.strip_prefix("pdf://")?;
        background.rsplit_once("#page=")?.1.parse().ok().filter(|number| *number > 0)
    }
}
