//! Handwriting strokes grouped into text lines from their geometry alone — the
//! unit the handwriting recognizer reads and the search index stores. Ported
//! from the editor's `groupInkLines` (editor-ai-capture.js), plus a horizontal
//! gap check so two columns on the same row stay two lines.

use crate::geometry::Rect;
use crate::stroke::stroke::Stroke;
use crate::tool::tool_type::ToolType;

/// A stroke joins a line when their vertical overlap covers this share of the
/// shorter of the two.
const LINE_OVERLAP: f32 = 0.4;
/// ...and it is no further from the line, sideways, than this many line heights.
// ponytail: fixed ratio; tune on real pages if wide word spacing splits lines.
const MAX_GAP_IN_LINE_HEIGHTS: f32 = 3.0;
/// A stroke taller than this many times the page's 90th-percentile stroke
/// height is drawing, not text. Not the median: Korean has many flat
/// horizontal strokes, which pull the median so low that 3× it cut real
/// letters (183 strokes on 60 of 235 library pages; plan §11.3-1).
// ponytail: fixed ratio, measured on the library (counts_left_out_strokes).
const MAX_HEIGHT_IN_P90: f32 = 2.0;
/// Below this many strokes the percentile says too little to call one "too tall".
const MIN_STROKES_FOR_TALL_CHECK: usize = 4;
/// Padding around a line's box so ascenders/descenders and stroke width fit.
pub const LINE_PADDING: f32 = 4.0;

#[derive(Clone, Debug, PartialEq)]
pub struct InkLine {
    /// Indices into the page's `strokes`, in the order a recognizer should read
    /// them (see [`reading_order`]).
    pub stroke_indices: Vec<usize>,
    /// Union of the strokes' boxes, padded by [`LINE_PADDING`].
    pub bbox: Rect,
}

/// Pen, ballpoint, fountain pen and pencil: highlighter, shapes and text boxes
/// are not handwriting.
pub fn is_handwriting(stroke: &Stroke) -> bool {
    matches!(
        stroke.tool_type,
        ToolType::Pen | ToolType::Ballpoint | ToolType::FountainPen | ToolType::Pencil
    ) && !stroke.points.is_empty()
}

/// The handwriting lines of a page's strokes, top to bottom.
pub fn group_ink_lines(strokes: &[Stroke]) -> Vec<InkLine> {
    let mut order: Vec<usize> = (0..strokes.len())
        .filter(|&index| is_handwriting(&strokes[index]))
        .filter(|&index| {
            let bbox = strokes[index].bounding_box;
            bbox.width > 0.0 || bbox.height > 0.0
        })
        .collect();
    // A margin bracket or an arrow across rows overlaps every row it spans and
    // would weld them into one line. Strokes far taller than the page's typical
    // stroke are drawing, not text: they join no line, so they are never read.
    let mut heights: Vec<f32> = order.iter().map(|&index| strokes[index].bounding_box.height).collect();
    if heights.len() >= MIN_STROKES_FOR_TALL_CHECK {
        heights.sort_by(f32::total_cmp);
        let limit = heights[(heights.len() * 9 / 10).min(heights.len() - 1)] * MAX_HEIGHT_IN_P90;
        order.retain(|&index| strokes[index].bounding_box.height <= limit);
    }
    let centre_y = |index: usize| {
        let bbox = strokes[index].bounding_box;
        bbox.y + bbox.height / 2.0
    };
    // Sorting by vertical centre first makes the greedy merge below stable.
    order.sort_by(|&a, &b| {
        centre_y(a)
            .total_cmp(&centre_y(b))
            .then(strokes[a].bounding_box.x.total_cmp(&strokes[b].bounding_box.x))
    });

    let mut lines: Vec<Group> = Vec::new();
    for index in order {
        let bbox = strokes[index].bounding_box;
        let stroke = Group {
            left: bbox.x,
            top: bbox.y,
            right: bbox.x + bbox.width,
            bottom: bbox.y + bbox.height,
            members: vec![index],
        };
        match lines.iter_mut().find(|line| line.joins(&stroke)) {
            Some(line) => line.absorb(stroke),
            None => lines.push(stroke),
        }
    }
    // Strokes arrive by height, not left to right, so the far end of a row can
    // start a line before the words that bridge the gap to its start exist —
    // leaving one row as two lines. Merge such pieces until none are left.
    // ponytail: quadratic in lines per page; fine for handwriting.
    'merge: loop {
        for i in 0..lines.len() {
            for j in i + 1..lines.len() {
                if lines[i].joins(&lines[j]) {
                    let piece = lines.swap_remove(j);
                    lines[i].absorb(piece);
                    continue 'merge;
                }
            }
        }
        break;
    }

    let mut lines: Vec<_> = lines
        .into_iter()
        .map(|group| (group.left, group.top, group.right, group.bottom, group.members))
        .collect();

    lines.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
    lines
        .into_iter()
        .map(|(left, top, right, bottom, members)| InkLine {
            stroke_indices: reading_order(strokes, members),
            bbox: Rect::new(
                left - LINE_PADDING,
                top - LINE_PADDING,
                right - left + 2.0 * LINE_PADDING,
                bottom - top + 2.0 * LINE_PADDING,
            ),
        })
        .collect()
}

/// A stroke or a line being built: its box and its strokes.
struct Group {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    members: Vec<usize>,
}

impl Group {
    /// Same row (enough vertical overlap) and close enough sideways.
    fn joins(&self, other: &Group) -> bool {
        let overlap = self.bottom.min(other.bottom) - self.top.max(other.top);
        let (height, other_height) = (self.bottom - self.top, other.bottom - other.top);
        let gap = (other.left - self.right).max(self.left - other.right);
        overlap > 0.0
            && overlap >= LINE_OVERLAP * height.min(other_height)
            && gap <= MAX_GAP_IN_LINE_HEIGHTS * height.max(other_height)
    }

    fn absorb(&mut self, other: Group) {
        self.left = self.left.min(other.left);
        self.top = self.top.min(other.top);
        self.right = self.right.max(other.right);
        self.bottom = self.bottom.max(other.bottom);
        self.members.extend(other.members);
    }
}

/// A line's strokes in the order to feed a recognizer: runs of consecutive
/// (written-order) strokes that overlap sideways form a chunk — roughly a
/// syllable or word written in one go — and the chunks go left to right, each
/// keeping its own stroke order. Recognizers segment by stroke order, so a word
/// squeezed into the middle of a line later would otherwise be read last.
fn reading_order(strokes: &[Stroke], mut members: Vec<usize>) -> Vec<usize> {
    members.sort_unstable();
    // (min x, max x, members)
    let mut chunks: Vec<(f32, f32, Vec<usize>)> = Vec::new();
    for index in members {
        let bbox = strokes[index].bounding_box;
        let (x0, x1) = (bbox.x, bbox.x + bbox.width);
        match chunks.last_mut() {
            Some((a, b, chunk)) if x0 <= *b + 2.0 && x1 >= *a - 2.0 => {
                *a = a.min(x0);
                *b = b.max(x1);
                chunk.push(index);
            }
            _ => chunks.push((x0, x1, vec![index])),
        }
    }
    chunks.sort_by(|a, b| a.0.total_cmp(&b.0));
    chunks.into_iter().flat_map(|chunk| chunk.2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::stroke_point::StrokePoint;
    use crate::stroke::stroke_style::StrokeStyle;

    fn stroke(tool: ToolType, x: f32, y: f32, width: f32) -> Stroke {
        Stroke::new(
            format!("s{x}_{y}"),
            "p".into(),
            tool,
            StrokeStyle::pen("#111111", 1.0),
            vec![StrokePoint::new(x, y, 1), StrokePoint::new(x + width, y + 10.0, 2)],
            1,
        )
    }

    #[test]
    fn lines_split_by_row_and_by_column_gap() {
        let strokes = vec![
            stroke(ToolType::Pen, 0.0, 0.0, 8.0),     // 0 row 1, left column
            stroke(ToolType::Pen, 30.0, 0.0, 8.0),    // 1 row 1, left column (gap 22 < 3 heights)
            stroke(ToolType::Pen, 0.0, 40.0, 8.0),    // 2 row 2
            stroke(ToolType::Pen, 15.0, 1.0, 8.0),    // 3 inserted into row 1 later
            stroke(ToolType::Pen, 300.0, 0.0, 8.0),   // 4 row 1, far right column
            stroke(ToolType::Highlighter, 0.0, 0.0, 50.0), // 5 not handwriting
        ];
        let lines = group_ink_lines(&strokes);
        let indices: Vec<Vec<usize>> = lines.iter().map(|line| line.stroke_indices.clone()).collect();
        // Row 1 reads 0, 3, 1 (the inserted word in its place), the far column apart.
        assert_eq!(indices, vec![vec![0, 3, 1], vec![4], vec![2]]);
        assert!(lines[0].bbox.x < 0.0 && lines[0].bbox.width > 38.0);
    }

    /// Review §10.2 #2: a margin bracket beside five rows and an arrow across
    /// three must not weld rows together; they belong to no line.
    #[test]
    fn a_bracket_or_an_arrow_across_rows_joins_no_line() {
        // Five rows of eight letter strokes, as a written line has.
        let mut strokes: Vec<Stroke> = (0..5)
            .flat_map(|row| (0..8).map(move |k| stroke(ToolType::Pen, 20.0 + 12.0 * k as f32, row as f32 * 30.0, 8.0)))
            .collect();
        let tall = |x: f32, height: f32| {
            Stroke::new(
                format!("tall{x}"),
                "p".into(),
                ToolType::Pen,
                StrokeStyle::pen("#111111", 1.0),
                vec![StrokePoint::new(x, 0.0, 1), StrokePoint::new(x + 2.0, height, 2)],
                1,
            )
        };
        strokes.push(tall(5.0, 140.0)); // bracket beside all five rows
        strokes.push(tall(50.0, 70.0)); // arrow across rows 1-3
        let lines = group_ink_lines(&strokes);
        assert_eq!(lines.len(), 5);
        assert!(lines.iter().all(|line| line.stroke_indices.len() == 8));
    }

    /// Manual count on real notes, read only (plan §11.3-1): how many
    /// handwriting strokes the tall-stroke rule leaves out of every line.
    /// `INKDESK_NOTES_DIR=<documents dir> cargo test --release --lib counts_left_out_strokes -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a directory of saved notes"]
    fn counts_left_out_strokes() {
        let dir = std::env::var("INKDESK_NOTES_DIR").expect("INKDESK_NOTES_DIR");
        let (mut pages, mut strokes, mut hit_pages, mut left_out, mut worst) = (0, 0, 0, 0, (0, 0));
        for entry in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let Ok(document) = serde_json::from_str::<crate::storage::document_data::DocumentData>(
                &std::fs::read_to_string(&path).unwrap(),
            ) else {
                continue;
            };
            for page in document.pages.iter().filter(|page| !page.is_deleted) {
                let ink = page.strokes.iter().filter(|s| is_handwriting(s)).count();
                if ink == 0 {
                    continue;
                }
                let lined: usize = group_ink_lines(&page.strokes).iter().map(|l| l.stroke_indices.len()).sum();
                pages += 1;
                strokes += ink;
                if ink > lined {
                    hit_pages += 1;
                    left_out += ink - lined;
                    if ink - lined > worst.0 {
                        worst = (ink - lined, ink);
                    }
                }
            }
        }
        println!("{pages} pages, {strokes} strokes: {left_out} strokes left out on {hit_pages} pages (worst page: {} of {})", worst.0, worst.1);
    }

    /// Seen by height, the row's right end comes first and its left end is too
    /// far from it; the middle word arriving last must still make it one line.
    #[test]
    fn a_row_seen_right_end_first_is_still_one_line() {
        let strokes = vec![
            stroke(ToolType::Pen, 0.0, 1.0, 8.0),   // left end, lowest centre
            stroke(ToolType::Pen, 25.0, 0.5, 8.0),  // middle
            stroke(ToolType::Pen, 50.0, 0.0, 8.0),  // right end, highest centre: seen first
        ];
        let lines = group_ink_lines(&strokes);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].stroke_indices, vec![0, 1, 2]);
    }
}
