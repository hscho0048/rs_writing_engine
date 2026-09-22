use serde::{Deserialize, Serialize};

use crate::geometry::Rect;
use crate::storage::page_data::{ImageItem, PageData};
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
    /// Wet previews the engine has thrown away: a stroke was in flight and the
    /// pointer was cancelled or left the surface, so the host must drop the
    /// preview items it has been drawing under these ids.
    ///
    /// Deliberately not `deleted_stroke_ids`: that field means committed ink was
    /// removed from the document, and hosts act on it — InkDesk's shell fires
    /// the erase haptic and triggers a save from it, neither of which is right
    /// for a stroke that never existed. A cancelled stroke is not a deletion.
    ///
    /// Last field on purpose. The packet travels over bincode (see `to_bytes`),
    /// where field order is the wire format: appending leaves every existing
    /// offset intact, so a host decoder that does not know about this field
    /// still reads the rest correctly. No `skip_serializing_if`, for the reason
    /// the other Option fields have none — an omitted field desyncs bincode.
    #[serde(default)]
    pub discarded_stroke_ids: Vec<String>,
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
            discarded_stroke_ids: Vec::new(),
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
            discarded_stroke_ids: Vec::new(),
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
            discarded_stroke_ids: Vec::new(),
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
            discarded_stroke_ids: Vec::new(),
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
            discarded_stroke_ids: Vec::new(),
        }
    }

    /// Full-page packet for a whole page: image items first (images sit below
    /// all ink), then the strokes. Use this, not `full_page`, wherever the
    /// packet stands for the page itself.
    pub fn full_page_of(page: &PageData, revision: u64) -> Self {
        let mut packet = Self::full_page(page.page_id.clone(), &page.strokes, revision);
        packet
            .render_items
            .splice(0..0, page.images.iter().map(RenderItem::from_image));
        packet
    }

    /// Incremental packet carrying image items (add, redo, undo of a delete,
    /// transforms).
    pub fn from_images(page_id: impl Into<String>, images: &[ImageItem], revision: u64) -> Self {
        let mut packet = Self::empty(page_id, revision);
        packet.render_items = images.iter().map(RenderItem::from_image).collect();
        packet.dirty_regions = images
            .iter()
            .map(|image| DirtyRegion::new(image.bounds()))
            .collect();
        packet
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
            discarded_stroke_ids: Vec::new(),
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
            discarded_stroke_ids: Vec::new(),
        }
    }

    pub fn updates(
        page_id: impl Into<String>,
        updated_strokes: &[&Stroke],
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
            discarded_stroke_ids: Vec::new(),
        }
    }

    /// A stroke under the pointer was thrown away (pointer cancel / leave), so
    /// the host can drop the wet preview it was drawing. See
    /// [`RenderPacket::discarded_stroke_ids`].
    pub fn discard(
        page_id: impl Into<String>,
        discarded_stroke_ids: Vec<String>,
        dirty_rects: Vec<Rect>,
        revision: u64,
    ) -> Self {
        Self {
            page_id: page_id.into(),
            render_items: Vec::new(),
            dirty_regions: dirty_rects.into_iter().map(DirtyRegion::new).collect(),
            deleted_stroke_ids: Vec::new(),
            selected_stroke_ids: Vec::new(),
            full_redraw: false,
            revision,
            discarded_stroke_ids,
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
            discarded_stroke_ids: Vec::new(),
        }
    }

    /// Encode the packet for FFI transport (#9c). Replaces the per-event
    /// `serde_json` string with bincode's compact binary form (little-endian,
    /// fixed-width integers). The JS side decodes the same layout.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        bincode::serialize(self).map_err(|error| error.to_string())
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
        self.discarded_stroke_ids.extend(packet.discarded_stroke_ids);
        if !packet.selected_stroke_ids.is_empty() {
            self.selected_stroke_ids = packet.selected_stroke_ids;
        }
        self.full_redraw = self.full_redraw || packet.full_redraw;
        self.revision = packet.revision;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::stroke::Stroke;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::stroke::stroke_style::StrokeStyle;
    use crate::tool::tool_type::ToolType;

    // #9c: the bincode transport must round-trip a packet exactly (the JS decoder
    // mirrors this layout). Covers enums, Option tags (points_start/audio/text),
    // nested Vec<RenderPoint>, and full_redraw.
    #[test]
    fn packet_survives_bincode_round_trip() {
        let stroke = Stroke::new(
            "stroke_0000000000000001".to_string(),
            "page_001".to_string(),
            ToolType::Pencil,
            StrokeStyle::pen("#abcdef", 3.5),
            vec![
                StrokePoint::new(1.0, 2.0, 1),
                StrokePoint::new(4.0, 6.0, 2),
                StrokePoint::new(9.0, 3.0, 3),
            ],
            7,
        );

        let mut packet = RenderPacket::full_page("page_001", std::slice::from_ref(&stroke), 42);
        // Exercise the Option<usize> tail marker and text/audio Option fields.
        packet
            .render_items
            .push(RenderItem::from_stroke_segment(&stroke, 1, true));
        packet.render_items[1].text = Some("hi".to_string());
        packet.render_items[1].audio_time_ms = Some(1234);
        packet.deleted_stroke_ids.push("stroke_gone".to_string());

        let bytes = packet.to_bytes().expect("encode");
        let decoded: RenderPacket = bincode::deserialize(&bytes).expect("decode");
        assert_eq!(packet, decoded);
    }

    // #6: batching pointer-move samples merges their incremental packets into one —
    // render items accumulate in order and the latest revision wins, with no full redraw.
    #[test]
    fn merge_accumulates_incremental_move_packets() {
        let stroke = Stroke::new(
            "stroke_0000000000000001".to_string(),
            "page_001".to_string(),
            ToolType::Pen,
            StrokeStyle::pen("#000000", 2.0),
            vec![
                StrokePoint::new(0.0, 0.0, 1),
                StrokePoint::new(5.0, 5.0, 2),
                StrokePoint::new(9.0, 2.0, 3),
            ],
            1,
        );
        let mut merged = RenderPacket::from_stroke_segment(&stroke, 0, true, 1);
        merged.merge(RenderPacket::from_stroke_segment(&stroke, 1, true, 2));
        merged.merge(RenderPacket::from_stroke_segment(&stroke, 2, true, 3));

        assert_eq!(merged.render_items.len(), 3);
        assert_eq!(merged.revision, 3);
        assert!(!merged.full_redraw);
    }

    // Prints a deterministic fixture for the JS decoder self-check. Run with
    // `cargo test emit_bincode_fixture -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn emit_bincode_fixture() {
        use crate::geometry::Rect;
        use crate::render::dirty_region::DirtyRegion;
        use crate::render::render_item::RenderPoint;
        use crate::render::render_layer::RenderLayerKind;
        use crate::stroke::stroke_style::BlendMode;

        let packet = RenderPacket {
            page_id: "p1".to_string(),
            render_items: vec![RenderItem {
                stroke_id: "s1".to_string(),
                tool_type: ToolType::Highlighter,
                color: "#111".to_string(),
                width: 2.0,
                opacity: 1.0,
                blend_mode: BlendMode::Multiply,
                points_start: Some(1),
                render_points: vec![RenderPoint {
                    x: 1.0,
                    y: 2.0,
                    pressure: 0.5,
                    width: 3.0,
                    speed: 0.0,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    azimuth: 0.0,
                    altitude: 0.0,
                    twist: 0.0,
                }],
                bounding_box: Rect::new(0.0, 0.0, 10.0, 20.0),
                is_preview: false,
                layer: RenderLayerKind::Writing,
                audio_time_ms: None,
                audio_session_id: None,
                text: Some("t".to_string()),
                path_d: Some("M1 2 L3 4".to_string()),
                path_joins: None,
                path_fill: false,
                grain_seed: None,
                // Non-zero so the JS codec self-check proves it reads the field.
                text_rotation: 90.0,
                // True for the same reason: a false byte is indistinguishable from padding.
                text_bold: true,
            }],
            dirty_regions: vec![DirtyRegion::new(Rect::new(1.0, 1.0, 1.0, 1.0))],
            deleted_stroke_ids: vec!["d1".to_string()],
            selected_stroke_ids: vec!["sel1".to_string()],
            full_redraw: true,
            revision: 9,
            discarded_stroke_ids: vec!["disc1".to_string()],
        };
        let bytes = packet.to_bytes().expect("encode");
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        println!("BINCODE_FIXTURE_HEX={hex}");
    }
}
