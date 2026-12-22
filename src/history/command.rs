use serde::{Deserialize, Serialize};

use crate::storage::page_data::{ImageItem, PageData};
use crate::stroke::stroke::Stroke;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
// The owned Stroke fields are part of the public command-construction API.
// Commands live only in the in-memory undo/redo stacks (never persisted); the
// serde derives just keep the JSON shape stable for the back-compat tests.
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
        /// Where the first piece landed (the original's slot, shifted by the
        /// replacements ahead of it). Undo puts the original back there even
        /// when no piece is left to mark the spot.
        #[serde(default)]
        landing_index: Option<usize>,
    },
    UpdateStroke {
        page_id: String,
        before: Stroke,
        after: Stroke,
    },
    /// A page that did not exist before (append, insert, duplicate). `snapshot` is
    /// the page as created, so redo after undo restores a duplicate's content;
    /// `visible_index` is where it landed among non-deleted pages.
    AddPage {
        page_id: String,
        visible_index: usize,
        snapshot: Box<PageData>,
        /// The page that was current before this one was added; undo goes
        /// back to it.
        #[serde(default)]
        previous_page_id: Option<String>,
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
        /// Where the page sat among ALL pages, soft-deleted ones included.
        #[serde(default)]
        from_position: Option<usize>,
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
