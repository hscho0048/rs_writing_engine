use std::collections::HashMap;

use super::render_item::RenderItem;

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
}
