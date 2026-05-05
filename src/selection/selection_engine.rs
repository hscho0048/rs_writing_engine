use serde::{Deserialize, Serialize};

use crate::storage::page_data::PageData;

use super::lasso_selection::LassoPath;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SelectionState {
    pub selected_stroke_ids: Vec<String>,
}

pub fn select_by_lasso(page: &PageData, lasso: &LassoPath) -> SelectionState {
    let lasso_bounds = lasso.bounding_box();
    let selected_stroke_ids = page
        .strokes
        .iter()
        .filter(|stroke| {
            stroke.bounding_box.intersects(&lasso_bounds)
                && lasso.contains_point(stroke.bounding_box.center())
        })
        .map(|stroke| stroke.stroke_id.clone())
        .collect();
    SelectionState {
        selected_stroke_ids,
    }
}
