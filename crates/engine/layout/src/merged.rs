//! Cells merged down over rows that run over pages: each page shows the lines of their text that fit in
//! their rows there, and the rest goes on at the top of the next.

use std::borrow::Cow;
use std::sync::Arc;

use kition_doc_doc::props::{Rgb, VAlign};
use kition_doc_geom::Rect;

use crate::table::{Cut, Merged, RowLayout, Sideways, divide, lowered, measure_cut};
use crate::{Ctx, PageBuilder, Placed, unmarked};

/// A merged cell whose last row is not placed yet.
pub(crate) struct Open {
    /// Its last row, and which cell of its first row it is.
    last: usize,
    cell: usize,
    /// Where its text belongs among the items of the current page, and the text, from the top of the
    /// cell's part there.
    at: usize,
    items: Vec<Placed>,
    fill: Option<(Rect, Rgb)>,
    /// The table's left edge, and the top of the cell's part on the page.
    x: f32,
    y: f32,
    /// Whether that part starts where a page has the most room for it.
    fresh: bool,
    /// How tall the text is with the cell's margins and borders.
    height: f32,
    align: VAlign,
    edges: (f32, f32),
    rules: [Vec<Placed>; 2],
    /// Text that runs up or down the cell is not shared out: all of it is in one part, the first where it fits
    /// between the cell's sides.
    sideways: Option<Arc<Sideways>>,
    /// How tall the cell is from its part on the page on.
    left: f32,
}

impl Open {
    /// Down to where its text is shown when the cell's part is `room` tall: where no page has more room, its first
    /// line or object is shown in any case.
    fn cut(&self, room: f32) -> Cut {
        Cut::new(&self.items, room - self.edges.1, self.fresh)
    }
    /// The same wherever the part starts.
    fn cut_there(&self, room: f32) -> Cut {
        Cut::new(&self.items, room - self.edges.1, false)
    }
}

/// The cells of `open` whose text is shared out over their rows.
fn shared(open: &[Open]) -> impl Iterator<Item = &Open> {
    open.iter().filter(|cell| cell.sideways.is_none())
}

/// Row `index` as tall as its own cells need it, without the text of those merged with cells below, and those.
pub(crate) fn apart(row: &RowLayout, index: usize) -> (Cow<'_, RowLayout>, Vec<Open>) {
    let mut whole = Cow::Borrowed(row);
    let start = |cell: &Merged| cell.items.start - usize::from(cell.filled);
    let mut cells = Vec::new();
    if !row.merged.is_empty() {
        let held = |k: usize| row.merged.iter().any(|cell| (start(cell)..cell.items.end).contains(&k));
        // Where each item is among those left.
        let mut place = Vec::with_capacity(row.items.len());
        let mut left = RowLayout { height: row.height, edges: row.edges, own: row.own, ..Default::default() };
        for (k, item) in row.items.iter().enumerate() {
            place.push(left.items.len());
            if !held(k) {
                left.items.push(item.clone());
            }
        }
        let at = |k: usize| place.get(k).copied().unwrap_or(left.items.len());
        left.frame = row.frame.iter().filter(|(k, _)| !held(*k)).map(|(k, frame)| (at(*k), *frame)).collect();
        for cell in row.aligned.iter().filter(|cell| !cell.items.is_empty() && !held(cell.items.start)) {
            let mut cell = cell.clone();
            cell.items = at(cell.items.start)..at(cell.items.end);
            left.aligned.push(cell);
        }
        for cell in &row.merged {
            let fill = row.items.get(start(cell)).filter(|_| cell.filled).and_then(|it| match it {
                Placed::Fill { rect, color } => Some((*rect, *color)),
                _ => None,
            });
            let mut items = row.items.get(cell.items.clone()).unwrap_or(&[]).to_vec();
            items.iter_mut().for_each(|it| it.translate(0.0, -cell.down));
            cells.push(Open {
                last: index + cell.rows - 1,
                cell: cell.cell,
                at: 0,
                items,
                fill,
                x: 0.0,
                y: 0.0,
                fresh: false,
                height: cell.height,
                align: cell.align,
                edges: cell.edges,
                rules: cell.rules.clone(),
                sideways: cell.sideways.clone(),
                left: cell.sideways.as_ref().map_or(0.0, |text| text.height),
            });
        }
        whole = Cow::Owned(left);
    }
    if (whole.height - whole.own).abs() > 0.01 {
        whole = Cow::Owned(whole.grown(whole.own - whole.height));
    }
    (whole, cells)
}

impl PageBuilder<'_> {
    /// The merged `cells` of a row, of which `row` is the part about to be placed at `x`, are `open` from here on.
    /// `fresh`: a page has no more room for them than here.
    pub(crate) fn open_merged(&mut self, row: &RowLayout, cells: Vec<Open>, x: f32, fresh: bool, open: &mut Vec<Open>) {
        let y = self.y;
        let Some(page) = self.page() else { return };
        for mut cell in cells {
            // After what belongs to the cell before it, whose area comes last.
            let areas = row.frame.iter().map(|(k, _)| *k).filter(|k| matches!(row.items.get(*k), Some(Placed::Cell { .. })));
            let before = cell.cell.checked_sub(1).and_then(|k| areas.clone().nth(k)).and_then(|k| row.items.get(..=k));
            let before = before.map_or(0, |items| items.iter().filter(|it| !matches!(it, Placed::Whole { .. })).count());
            (cell.at, cell.x, cell.y, cell.fresh) = (page.items.len() + before, x, y, fresh);
            open.push(cell);
        }
    }

    /// Puts `row` of a table whose left side is at `x` on the page, from `self.y` down.
    pub(crate) fn place_row(&mut self, row: &RowLayout, x: f32) {
        let y = self.y;
        if let Some(page) = self.page() {
            page.items.extend(unmarked(row.items.iter().cloned()).map(|mut it| {
                it.translate(x, y);
                it
            }));
        }
        self.y += row.height;
    }

    /// Row `index` ends at `self.y`, and with it the merged cells it is the last row of.
    pub(crate) fn close_merged(&mut self, ctx: &mut Ctx, index: usize, open: &mut Vec<Open>) {
        let foot = self.y;
        for k in 0..open.len() {
            if let Some(cell) = open.get_mut(k).filter(|cell| cell.last <= index) {
                let (mut items, mut height) = (std::mem::take(&mut cell.items), cell.height);
                if let Some(text) = &cell.sideways {
                    height = foot - cell.y;
                    if !items.is_empty() && (height - text.height).abs() > 0.01 {
                        items = text.set(ctx, height, None);
                    }
                }
                self.show(open, k, items, foot, height);
            }
        }
        open.retain(|cell| cell.last > index);
    }

    /// Puts `items`, the text of the merged cell `k`, `height` tall, on the page between the cell's top there and `foot`.
    fn show(&mut self, open: &mut [Open], k: usize, items: Vec<Placed>, foot: f32, height: f32) {
        let (Some(cell), Some(page)) = (open.get(k), self.page()) else { return };
        let room = foot - cell.y;
        let down = lowered(cell.align, room, height);
        let fill = cell.fill.map(|(rect, color)| Placed::Fill { rect: Rect::new(rect.x + cell.x, cell.y, rect.w, room), color });
        let text = unmarked(items).map(|mut it| {
            it.translate(cell.x, cell.y + down);
            it
        });
        let (at, before) = (cell.at.min(page.items.len()), page.items.len());
        page.items.splice(at..at, fill.into_iter().chain(text).collect::<Vec<_>>());
        let added = page.items.len() - before;
        for (other, cell) in open.iter_mut().enumerate() {
            if cell.at > at || (cell.at == at && other > k) {
                cell.at += added;
            }
        }
    }

    /// The rows of the table go on in the next column or page: the merged cells `open` show what fits above
    /// `self.y`, and close there.
    pub(crate) fn part_merged(&mut self, ctx: &mut Ctx, open: &mut [Open]) {
        let foot = self.y;
        for k in 0..open.len() {
            let Some(cell) = open.get_mut(k) else { continue };
            let room = foot - cell.y;
            let cut = cell.cut(room);
            let first_moved = measure_cut(&cell.items, cut).1;
            let (items, height) = if let Some(text) = &cell.sideways {
                cell.left -= room;
                // Where it does not fit here, it waits for a higher part, if the whole cell has room for it.
                let later = cell.left.max(cell.height) > room + 0.01;
                let items = if cell.items.is_empty() || (later && !text.fits(ctx, room) && text.fits(ctx, text.height)) {
                    Vec::new()
                } else {
                    (cell.items, cell.height) = (Vec::new(), 0.0);
                    text.set(ctx, room, None)
                };
                (items, room)
            } else if first_moved == f32::MAX {
                (std::mem::take(&mut cell.items), std::mem::take(&mut cell.height))
            } else {
                let shift = first_moved - cell.edges.0;
                let (here, rest) = divide(&cell.items, cut, room, shift);
                (cell.items, cell.height) = (rest, cell.height - shift);
                (here, first_moved + cell.edges.1)
            };
            self.show(open, k, items, foot, height);
            let Some(cell) = open.get_mut(k) else { continue };
            // The rest starts at the top of the next part.
            cell.align = VAlign::Top;
            let (x, mut rules) = (cell.x, cell.rules[1].clone());
            rules.iter_mut().for_each(|it| it.translate(x, foot));
            if let Some(page) = self.page() {
                page.items.extend(rules);
            }
        }
    }

    /// The merged cells `open` go on from `self.y` on, in a column whose tables stand at `x`.
    pub(crate) fn resume_merged(&mut self, open: &mut [Open], x: f32) {
        let y = self.y;
        let Some(page) = self.page() else { return };
        for cell in open.iter_mut() {
            (cell.at, cell.x, cell.y, cell.fresh) = (page.items.len(), x, y, true);
            let mut rules = cell.rules[0].clone();
            rules.iter_mut().for_each(|it| it.translate(x, y));
            page.items.extend(rules);
        }
    }
}

/// How tall row `index`, which starts at `y`, has to be for the text of the cells merged down to it.
pub(crate) fn needed(open: &[Open], index: usize, y: f32) -> f32 {
    open.iter().filter(|cell| cell.last == index).map(|cell| cell.y + cell.height - y).fold(0.0, f32::max)
}

/// How much of that a part of the row no taller than `room` shows.
pub(crate) fn shown(open: &[Open], index: usize, y: f32, room: f32) -> f32 {
    let bottom = |cell: &Open| measure_cut(&cell.items, cell.cut_there(y + room - cell.y)).0.map(|bottom| cell.y + bottom + cell.edges.1 - y);
    shared(open).filter(|cell| cell.last == index).filter_map(bottom).fold(0.0, f32::max)
}

/// Whether all of the text merged down to row `index` ends above `foot`, if not the space below it.
pub(crate) fn fits(ctx: &mut Ctx, open: &[Open], index: usize, foot: f32) -> bool {
    open.iter().filter(|cell| cell.last == index).all(|cell| {
        let room = foot - cell.y;
        match &cell.sideways {
            Some(text) => cell.fresh || cell.height <= room + 0.01 || text.fits(ctx, room),
            None => measure_cut(&cell.items, cell.cut_there(room)).1 == f32::MAX,
        }
    })
}

/// Whether a page cannot share out what is left of the text merged down to row `index` any further: it is one
/// line or object, taller than the `room` its cell has there.
pub(crate) fn is_one_piece(open: &[Open], index: usize, foot: f32) -> bool {
    shared(open).filter(|cell| cell.last == index).all(|cell| measure_cut(&cell.items, cell.cut(foot - cell.y)).1 == f32::MAX)
}

/// Whether a cell of `cells` has text and not one line of it fits in a part `room` tall.
pub(crate) fn starts_below(cells: &[Open], room: f32) -> bool {
    shared(cells).any(|cell| {
        let (kept, moved) = measure_cut(&cell.items, cell.cut_there(room));
        kept.is_none() && moved < f32::MAX
    })
}
