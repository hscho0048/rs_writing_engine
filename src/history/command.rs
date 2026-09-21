use serde::{Deserialize, Serialize};

use crate::storage::page_data::{ImageItem, PageData};
use crate::stroke::stroke::Stroke;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
// The owned Stroke fields are part of the public command-construction API and
// persisted JSON contract. Boxing them only to shrink this enum would break Rust callers.
#[allow(clippy::large_enum_variant)]
pub enum Command {
    Batch {
        commands: Vec<Command>,
    },
    AddStroke {
        page_id: String,
        stroke: Stroke,
    },
    DeleteStroke {
        page_id: String,
        strokes: Vec<Stroke>,
        /// Original index of each stroke in `strokes`, so undo can restore z-order.
        #[serde(default)]
        indices: Vec<usize>,
    },
    ReplaceStroke {
        page_id: String,
        original: Stroke,
        replacements: Vec<Stroke>,
    },
    ClearPage {
        page_id: String,
        strokes: Vec<Stroke>,
        /// Original index of each stroke in `strokes`, so undo can restore z-order.
        #[serde(default)]
        indices: Vec<usize>,
    },
    UpdateStroke {
        page_id: String,
        before: Stroke,
        after: Stroke,
    },
    MoveSelection {
        page_id: String,
        stroke_ids: Vec<String>,
        dx: f32,
        dy: f32,
    },
    ResizeSelection {
        page_id: String,
        stroke_ids: Vec<String>,
        scale_x: f32,
        scale_y: f32,
    },
    RotateSelection {
        page_id: String,
        stroke_ids: Vec<String>,
        degrees: f32,
    },
    ChangeStyle {
        page_id: String,
        stroke_ids: Vec<String>,
    },
    AddAnnotation {
        page_id: String,
        annotation_id: String,
    },
    DeleteAnnotation {
        page_id: String,
        annotation_id: String,
    },
    /// A page that did not exist before (append, insert, duplicate). `snapshot` is
    /// the page as created, so redo after undo restores a duplicate's content;
    /// `visible_index` is where it landed among non-deleted pages.
    AddPage {
        page_id: String,
        visible_index: usize,
        snapshot: Box<PageData>,
    },
    DeletePage {
        page_id: String,
    },
    /// A soft-deleted page brought back (restore button, or add_page reviving an
    /// id). Recorded so a later undo/redo never replays a stale DeletePage.
    RestorePage {
        page_id: String,
    },
    /// Quarter turns clockwise (1 = 90° CW, 3 = 90° CCW). Undo applies 4 − n.
    RotatePage {
        page_id: String,
        quarter_turns: u8,
    },
    ReorderPage {
        page_id: String,
        from_index: usize,
        to_index: usize,
    },
    AddImage {
        page_id: String,
        image: ImageItem,
    },
    DeleteImages {
        page_id: String,
        images: Vec<ImageItem>,
        /// Original index of each image in `images`, so undo can restore z-order.
        indices: Vec<usize>,
    },
    /// An image moved/scaled by a selection transform (the image twin of
    /// `UpdateStroke`, batched with it so one gesture is one undo entry).
    UpdateImage {
        page_id: String,
        before: ImageItem,
        after: ImageItem,
    },
}
