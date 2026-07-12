use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::stroke::stroke::Stroke;

use super::dirty_region::DirtyRegion;
use super::render_item::RenderItem;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenderPacket {
    pub page_id: String,
    pub render_items: Vec<RenderItem>,
    pub dirty_regions: Vec<DirtyRegion>,
    pub deleted_stroke_ids: Vec<String>,
    #[serde(default)]
    pub selected_stroke_ids: Vec<String>,
    pub full_redraw: bool,
    pub revision: u64,
}

impl RenderPacket {
    pub fn empty(page_id: impl Into<String>, revision: u64) -> Self {
        Self {
            page_id: page_id.into(),
            render_items: Vec::new(),
            dirty_regions: Vec::new(),
            deleted_stroke_ids: Vec::new(),
            selected_stroke_ids: Vec::new(),
            full_redraw: false,
            revision,
        }
    }

    pub fn from_stroke(stroke: &Stroke, is_preview: bool, revision: u64) -> Self {
        Self {
            page_id: stroke.page_id.clone(),
            render_items: vec![RenderItem::from_stroke(stroke, is_preview)],
            dirty_regions: vec![DirtyRegion::new(stroke.bounding_box)],
            deleted_stroke_ids: Vec::new(),
            selected_stroke_ids: Vec::new(),
            full_redraw: false,
            revision,
        }
    }

    pub fn from_stroke_segment(
        stroke: &Stroke,
        start_index: usize,
        is_preview: bool,
        revision: u64,
    ) -> Self {
        Self {
            page_id: stroke.page_id.clone(),
            render_items: vec![RenderItem::from_stroke_segment(
                stroke,
                start_index,
                is_preview,
            )],
            dirty_regions: vec![DirtyRegion::new(stroke.bounding_box)],
            deleted_stroke_ids: Vec::new(),
            selected_stroke_ids: Vec::new(),
            full_redraw: false,
            revision,
        }
    }

    pub fn from_strokes(
        page_id: impl Into<String>,
        strokes: &[Stroke],
        is_preview: bool,
        revision: u64,
    ) -> Self {
        let page_id = page_id.into();
        Self {
            page_id,
            render_items: strokes
                .iter()
                .map(|stroke| RenderItem::from_stroke(stroke, is_preview))
                .collect(),
            dirty_regions: strokes
                .iter()
                .map(|stroke| DirtyRegion::new(stroke.bounding_box))
                .collect(),
            deleted_stroke_ids: Vec::new(),
            selected_stroke_ids: Vec::new(),
            full_redraw: false,
            revision,
        }
    }

    pub fn full_page(page_id: impl Into<String>, strokes: &[Stroke], revision: u64) -> Self {
        let page_id = page_id.into();
        Self {
            page_id,
            render_items: strokes
                .iter()
                .map(|stroke| RenderItem::from_stroke(stroke, false))
                .collect(),
            dirty_regions: Vec::new(),
            deleted_stroke_ids: Vec::new(),
            selected_stroke_ids: Vec::new(),
            full_redraw: true,
            revision,
        }
    }

    pub fn deletion(
        page_id: impl Into<String>,
        stroke_ids: Vec<String>,
        dirty_rects: Vec<Rect>,
        revision: u64,
    ) -> Self {
        Self {
            page_id: page_id.into(),
            render_items: Vec::new(),
            dirty_regions: dirty_rects.into_iter().map(DirtyRegion::new).collect(),
            deleted_stroke_ids: stroke_ids,
            selected_stroke_ids: Vec::new(),
            full_redraw: false,
            revision,
        }
    }

    pub fn replacement(
        page_id: impl Into<String>,
        deleted_stroke_ids: Vec<String>,
        replacement_strokes: &[Stroke],
        dirty_rects: Vec<Rect>,
        revision: u64,
    ) -> Self {
        let mut dirty_regions: Vec<DirtyRegion> =
            dirty_rects.into_iter().map(DirtyRegion::new).collect();
        dirty_regions.extend(
            replacement_strokes
                .iter()
                .map(|stroke| DirtyRegion::new(stroke.bounding_box)),
        );

        Self {
            page_id: page_id.into(),
            render_items: replacement_strokes
                .iter()
                .map(|stroke| RenderItem::from_stroke(stroke, false))
                .collect(),
            dirty_regions,
            deleted_stroke_ids,
            selected_stroke_ids: Vec::new(),
            full_redraw: false,
            revision,
        }
    }

    pub fn updates(
        page_id: impl Into<String>,
        updated_strokes: &[Stroke],
        dirty_rects: Vec<Rect>,
        selected_stroke_ids: Vec<String>,
        revision: u64,
    ) -> Self {
        let mut dirty_regions: Vec<DirtyRegion> =
            dirty_rects.into_iter().map(DirtyRegion::new).collect();
        dirty_regions.extend(
            updated_strokes
                .iter()
                .map(|stroke| DirtyRegion::new(stroke.bounding_box)),
        );

        Self {
            page_id: page_id.into(),
            render_items: updated_strokes
                .iter()
                .map(|stroke| RenderItem::from_stroke(stroke, false))
                .collect(),
            dirty_regions,
            deleted_stroke_ids: Vec::new(),
            selected_stroke_ids,
            full_redraw: false,
            revision,
        }
    }

    pub fn selection(
        page_id: impl Into<String>,
        selected_stroke_ids: Vec<String>,
        deleted_preview_ids: Vec<String>,
        revision: u64,
    ) -> Self {
        Self {
            page_id: page_id.into(),
            render_items: Vec::new(),
            dirty_regions: Vec::new(),
            deleted_stroke_ids: deleted_preview_ids,
            selected_stroke_ids,
            full_redraw: false,
            revision,
        }
    }

    pub(crate) fn merge(&mut self, packet: Self) {
        if packet.full_redraw {
            *self = packet;
            return;
        }

        self.page_id = packet.page_id;
        self.render_items.extend(packet.render_items);
        self.dirty_regions.extend(packet.dirty_regions);
        self.deleted_stroke_ids.extend(packet.deleted_stroke_ids);
        if !packet.selected_stroke_ids.is_empty() {
            self.selected_stroke_ids = packet.selected_stroke_ids;
        }
        self.full_redraw = self.full_redraw || packet.full_redraw;
        self.revision = packet.revision;
    }
}
