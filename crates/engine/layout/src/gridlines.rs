//! Table gridlines: the light dashed lines the editor shows where a table's cells have no border
//! (Table Layout › View Gridlines). They are never in print or a PDF.

use kition_doc_doc::Document;
use kition_doc_doc::props::{Rgb, VMerge};

use crate::Placed;
use crate::display::{Draw, Stroke};

/// The colour of a gridline: light enough not to be taken for a border.
pub const GRIDLINE: Rgb = Rgb(0xBF, 0xBF, 0xBF);
/// Its width, points.
const WIDTH: f32 = 0.5;
/// How far from a cell's edge a line still stands on it (a wide border's middle is off the edge).
const NEAR: f32 = 1.5;

/// A line along one axis: its place across, and from where to where it runs.
#[derive(Clone, Copy, Debug)]
struct Run {
    at: f32,
    from: f32,
    to: f32,
}

/// Lines of one direction, sorted by their place once all are in.
#[derive(Default)]
struct Runs(Vec<Run>);

impl Runs {
    fn sorted(mut self) -> Runs {
        self.0.sort_by(|a, b| a.at.total_cmp(&b.at));
        self
    }

    /// Whether a line stands on the middle of `run`.
    fn cover(&self, run: Run) -> bool {
        let middle = (run.from + run.to) / 2.0;
        let first = self.0.partition_point(|r| r.at < run.at - NEAR);
        self.0.iter().skip(first).take_while(|r| r.at <= run.at + NEAR).any(|r| r.from <= middle && middle <= r.to)
    }
}

/// The gridlines of the tables in `items`: each cell edge without a border, an edge two cells
/// share once, and none inside cells merged down.
pub(crate) fn draw(doc: &Document, items: &[Placed], alpha: f32, out: &mut Vec<Draw>) {
    if !items.iter().any(|it| matches!(it, Placed::Cell { .. })) {
        return;
    }
    let (mut flat, mut upright) = (Runs::default(), Runs::default());
    // The edges asked for, the flat ones first.
    let mut edges: Vec<(bool, Run)> = Vec::new();
    for it in items {
        match it {
            Placed::Rule { x0, y0, x1, y1, .. } if (y0 - y1).abs() < 0.01 => flat.0.push(Run { at: *y0, from: x0.min(*x1), to: x0.max(*x1) }),
            Placed::Rule { x0, y0, y1, .. } => upright.0.push(Run { at: *x0, from: y0.min(*y1), to: y0.max(*y1) }),
            Placed::Cell { rect, table, row, cell, story } => {
                let across = |at: f32| Run { at, from: rect.x, to: rect.right() };
                let down = |at: f32| Run { at, from: rect.y, to: rect.bottom() };
                let merged =
                    doc.table(*story, table).and_then(|t| t.rows.get(*row)?.cells.get(*cell)).is_some_and(|c| c.props.vmerge == VMerge::Continue);
                if merged {
                    // The cell runs on from the one above: its top is no edge, nor is that one's bottom.
                    flat.0.push(across(rect.y));
                } else {
                    edges.push((true, across(rect.y)));
                }
                edges.push((true, across(rect.bottom())));
                edges.push((false, down(rect.x)));
                edges.push((false, down(rect.right())));
            }
            _ => {}
        }
    }
    let (flat, upright) = (flat.sorted(), upright.sorted());
    let mut seen = std::collections::HashSet::new();
    for (is_flat, run) in edges {
        let key = |v: f32| (v * 4.0).round() as i64;
        let borders = if is_flat { &flat } else { &upright };
        if borders.cover(run) || !seen.insert((is_flat, key(run.at), key(run.from), key(run.to))) {
            continue;
        }
        let (x0, y0, x1, y1) = if is_flat { (run.from, run.at, run.to, run.at) } else { (run.at, run.from, run.at, run.to) };
        out.push(Draw::Line { x0, y0, x1, y1, width: WIDTH, color: GRIDLINE, stroke: Stroke::Dashed, alpha });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::{DisplayOptions, page_display};
    use crate::{LayoutCache, LayoutOptions, layout};
    use kition_doc_doc::props::{Border, BorderStyle, Borders};
    use kition_doc_doc::{Block, Path, StoryRef, Table};

    /// The gridlines of a page with `t`: `[x0, y0, x1, y1]` each, to the point.
    fn gridlines(t: Table, on: bool) -> Vec<[i32; 4]> {
        let mut d = Document::from_text("before\nafter");
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
        let l = layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
        page_display(&d, &l.pages[0], &DisplayOptions { gridlines: on, ..Default::default() })
            .into_iter()
            .filter_map(|i| match i {
                Draw::Line { x0, y0, x1, y1, color: GRIDLINE, stroke: Stroke::Dashed, .. } => Some([x0, y0, x1, y1].map(|v| v.round() as i32)),
                _ => None,
            })
            .collect()
    }

    fn borderless() -> Table {
        let mut t = Table::new(2, 2, 400.0);
        t.props.style = None;
        t.props.borders = Some(Borders::default());
        t
    }

    #[test]
    fn a_table_without_borders_shows_each_edge_once_on_screen_only() {
        // Three lines across and three down, each in two pieces.
        assert_eq!(gridlines(borderless(), true).len(), 12);
        assert!(gridlines(borderless(), false).is_empty());
    }

    #[test]
    fn a_border_takes_the_place_of_the_gridline() {
        let mut t = borderless();
        let line = Border { style: BorderStyle::Single, width: 0.5, ..Default::default() };
        t.props.borders = Some(Borders { top: Some(line.clone()), bottom: Some(line), ..Default::default() });
        // The top and the bottom are borders: the middle line across and the three down are left.
        assert_eq!(gridlines(t, true).len(), 8);
    }

    #[test]
    fn cells_merged_down_have_no_gridline_inside() {
        let mut t = borderless();
        t.rows[0].cells[0].props.vmerge = VMerge::Restart;
        t.rows[1].cells[0].props.vmerge = VMerge::Continue;
        assert_eq!(gridlines(t, true).len(), 11);
    }
}
