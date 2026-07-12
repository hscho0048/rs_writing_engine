use std::collections::HashMap;

use super::render_item::RenderItem;
use crate::stroke::stroke::Stroke;

#[derive(Clone, Debug, Default)]
pub struct RenderCache {
    items_by_stroke_id: HashMap<String, RenderItem>,
}

impl RenderCache {
    pub fn upsert(&mut self, item: RenderItem) {
        self.items_by_stroke_id.insert(item.stroke_id.clone(), item);
    }

    pub fn remove(&mut self, stroke_id: &str) {
        self.items_by_stroke_id.remove(stroke_id);
    }

    pub fn clear(&mut self) {
        self.items_by_stroke_id.clear();
    }

    pub(crate) fn upsert_strokes(&mut self, strokes: &[Stroke]) {
        for stroke in strokes {
            self.upsert(RenderItem::from_stroke(stroke, false));
        }
    }

    pub(crate) fn remove_strokes(&mut self, stroke_ids: &[String]) {
        for stroke_id in stroke_ids {
            self.remove(stroke_id);
        }
    }
}
