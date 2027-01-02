//! Table layout: column widths, cell boxes, row heights, merged cells, borders and shading,
//! table-style conditional formatting. Rows are laid out as free-standing boxes; pagination
//! moves whole rows or splits them between lines (`split_row`).

use std::borrow::Cow;
use std::sync::Arc;

use kition_doc_doc::numbering::Counters;
use kition_doc_doc::props::{Align, Border, Borders, HeightRule, Rgb, TextDirection, VAlign, VMerge};
use kition_doc_doc::styles::{TableStyleParts, TableStyleProps};
use kition_doc_doc::table::Cell;
use kition_doc_doc::{Block, Blocks, Paragraph, StoryRef, Table};
use kition_doc_geom::Rect;

use crate::borders::{self, Edge};
use crate::para::{CellText, ClKind, ParaLayout};
use crate::{BoxLayout, Ctx, Placed, layout_box};

#[derive(Clone, Default)]
pub struct RowLayout {
    pub height: f32,
    /// What a part of the row has above its text, and below it: the cells' widest margins and their borders.
    pub edges: (f32, f32),
    /// How tall it is without what a cell merged over the rows before adds to it.
    pub own: f32,
    /// Its cells merged with cells below.
    pub merged: Vec<Merged>,
    /// Its cells with their text in the middle or at the bottom.
    pub aligned: Vec<Aligned>,
    /// Which of its items are its cells themselves, not what is in them, in their order.
    pub frame: Vec<(usize, Frame)>,
    /// Items relative to the table's top-left (x) and the row's top (y).
    pub items: Vec<Placed>,
}

/// An item of a row that belongs to a cell itself. Where the row goes on on another page, each part has its
/// cells closed: the item is in both.
#[derive(Clone, Copy)]
pub enum Frame {
    /// The cell's shading or its area: as tall as the part.
    Area,
    /// A line of its top border.
    Top,
    /// A line of its bottom border, this far below the foot of a part that is not the row's last.
    Foot(f32),
    /// A line of its left or right border, which ends this far above the foot of such a part.
    Side(f32),
}

impl Frame {
    /// `item` in a part of its row that is not the last, which ends at `end`.
    fn above(self, item: &Placed, end: f32) -> Placed {
        let mut item = item.clone();
        match (&mut item, self) {
            (Placed::Fill { rect, .. } | Placed::Cell { rect, .. }, _) => rect.h = (end - rect.y).max(0.0),
            (Placed::Rule { y0, y1, .. }, Frame::Foot(below)) => (*y0, *y1) = (end + below, end + below),
            (Placed::Rule { y0, y1, .. }, Frame::Side(above)) => *y1 = (end - above).max(*y0),
            _ => {}
        }
        item
    }
    /// `item` in a row that is `by` taller.
    fn grown(self, item: &mut Placed, by: f32) {
        match (item, self) {
            (Placed::Fill { rect, .. } | Placed::Cell { rect, .. }, _) => rect.h = (rect.h + by).max(0.0),
            (Placed::Rule { y0, y1, .. }, Frame::Foot(_)) => (*y0, *y1) = (*y0 + by, *y1 + by),
            (Placed::Rule { y0, y1, .. }, Frame::Side(_)) => *y1 = (*y1 + by).max(*y0),
            _ => {}
        }
    }
}

/// How far a cell reaches past its text, to the left, to the right and above.
#[derive(Clone, Copy)]
pub(crate) struct CellEdges {
    pub left: f32,
    pub right: f32,
    pub top: f32,
}

/// A cell with its text in the middle or at the bottom of a row: where the row goes on on the next page, the
/// text is shared out from the top of the cell.
#[derive(Clone)]
pub struct Aligned {
    /// Its text among the row's items.
    pub items: std::ops::Range<usize>,
    /// How tall it is with its margins and borders, and how far its alignment moved it down.
    pub height: f32,
    pub down: f32,
    pub align: VAlign,
}

/// How far down text `height` tall stands in `room`.
pub(crate) fn lowered(align: VAlign, room: f32, height: f32) -> f32 {
    match align {
        VAlign::Top => 0.0,
        VAlign::Center => ((room - height) / 2.0).max(0.0),
        VAlign::Bottom => (room - height).max(0.0),
    }
}

/// A cell merged with cells below it: what of a row is its text, to share out where the rows run over pages.
#[derive(Clone)]
pub struct Merged {
    /// How many rows it is merged over, and which cell of the first it is.
    pub rows: usize,
    pub cell: usize,
    /// Its text among the row's items, the shading behind it one before when `filled`.
    pub items: std::ops::Range<usize>,
    pub filled: bool,
    /// How tall it is with its margins and borders, how far its alignment moved it down, and the alignment.
    pub height: f32,
    pub down: f32,
    pub align: VAlign,
    /// See [`RowLayout::edges`].
    pub edges: (f32, f32),
    /// Its top and bottom border, at 0.
    pub rules: [Vec<Placed>; 2],
    /// Its text when that runs up or down the cell: it is not shared out.
    pub sideways: Option<Arc<Sideways>>,
}

impl RowLayout {
    /// The row `by` taller (or lower, below 0): its foot moves, and with it the text in the middle or at the
    /// bottom of its cells.
    pub fn grown(&self, by: f32) -> RowLayout {
        let mut row = self.clone();
        row.height += by;
        for (item, frame) in &row.frame {
            if let Some(item) = row.items.get_mut(*item) {
                frame.grown(item, by);
            }
        }
        for cell in &mut row.aligned {
            let down = lowered(cell.align, row.height, cell.height);
            let more = down - std::mem::replace(&mut cell.down, down);
            row.items.get_mut(cell.items.clone()).unwrap_or_default().iter_mut().for_each(|it| it.translate(0.0, more));
        }
        row
    }

    /// Its cells without what is in them, `height` tall.
    pub fn bare(&self, height: f32) -> RowLayout {
        let mut row = RowLayout { height, own: height, edges: self.edges, ..Default::default() };
        for (item, frame) in &self.frame {
            let Some(mut item) = self.items.get(*item).cloned() else { continue };
            frame.grown(&mut item, height - self.height);
            row.frame.push((row.items.len(), *frame));
            row.items.push(item);
        }
        row
    }

    /// The row with the text of all its cells at their tops.
    pub fn topped(&self) -> Cow<'_, RowLayout> {
        if self.aligned.iter().all(|cell| cell.down == 0.0) {
            return Cow::Borrowed(self);
        }
        let mut row = self.clone();
        for cell in &mut row.aligned {
            let down = std::mem::take(&mut cell.down);
            row.items.get_mut(cell.items.clone()).unwrap_or_default().iter_mut().for_each(|it| it.translate(0.0, -down));
        }
        Cow::Owned(row)
    }
}

pub struct TableLayout {
    /// Table x offset within the column.
    pub x: f32,
    pub width: f32,
    /// How far the borders on its left and right side reach past it.
    pub beyond: (f32, f32),
    pub rows: Vec<RowLayout>,
}

/// Whether every character of a cell's text is East Asian: its lines may end after any of them.
fn is_all_east_asian(cell: &Cell) -> bool {
    let paras = || cell.blocks.iter().map(|block| block.as_para());
    paras().all(|p| p.is_some_and(|p| p.text.chars().all(crate::kinsoku::is_east_asian))) && paras().flatten().any(|p| !p.text.is_empty())
}

/// The longest line turned text gets when its row height isn't exact (a Letter page's body
/// height): longer text wraps.
const TURNED_MAX: f32 = 648.0;
/// The longest line turned text ever gets (the largest page, 22 inches).
const TURNED_LIMIT: f32 = 1584.0;

/// A cell whose text is turned, between the two passes of [`layout_table`].
struct Turned {
    turn: TextDirection,
    /// Line length it was laid out with, and how far its lines reach across the cell.
    len: f32,
    across: f32,
    /// List counters and equation count before the cell, to lay it out again the same way.
    snap: (Counters, u32),
    /// Its formatting region (header row, total row, first column, last column, row band, column
    /// band) and cell index in the row.
    region: Region,
    ci: usize,
    /// Top margin plus top border band.
    top: f32,
}

/// Text that runs up or down a cell: what it takes to set it in a part of the cell of any height.
pub struct Sideways {
    story: StoryRef,
    path: Vec<u32>,
    blocks: Blocks,
    text: Option<CellText>,
    depth: usize,
    turn: TextDirection,
    /// List counters and equation count before the cell, to lay it out again the same way.
    before: (Counters, u32),
    /// The side its lines are set from, the room they have from there, and where in it they are.
    x: f32,
    room: f32,
    align: VAlign,
    /// Where its lines start below the cell's top, and how much shorter than the cell they are.
    top: f32,
    insets: f32,
    /// The size of the cell it was set in first.
    width: f32,
    pub(crate) height: f32,
    /// The line grid of the table's text.
    grid: Option<f32>,
}

impl Sideways {
    /// How long its lines may be in a cell `height` tall: they run the cell's whole height.
    fn length(&self, height: f32) -> f32 {
        (height - self.insets).clamp(4.0, TURNED_LIMIT)
    }

    /// Its lines, `len` long, and how far they reach across the cell.
    fn lay(&self, ctx: &mut Ctx, len: f32) -> (Vec<Placed>, f32) {
        // Same list numbers as the first layout: lay it out from the same counters.
        let now = (std::mem::replace(&mut ctx.counters, self.before.0.clone()), std::mem::replace(&mut ctx.eq_count, self.before.1));
        let grid = std::mem::replace(&mut ctx.grid_pitch, self.grid);
        let laid = layout_box(ctx, self.story, &self.blocks, &self.path, len, self.text.as_ref(), self.depth, None, None);
        ctx.grid_pitch = grid;
        (ctx.counters, ctx.eq_count) = now;
        (laid.items, laid.height.max(laid.floats_bottom))
    }

    /// Whether its lines stand side by side between the cell's sides in a part of it `height` tall.
    pub(crate) fn fits(&self, ctx: &mut Ctx, height: f32) -> bool {
        self.lay(ctx, self.length(height)).1 <= self.width + 0.01
    }

    /// The text in a cell, or a part of one, `height` tall, its top at 0. `laid`: as laid out before, how far
    /// its lines reach across the cell, and how long they may be.
    pub(crate) fn set(&self, ctx: &mut Ctx, height: f32, laid: Option<(Vec<Placed>, f32, f32)>) -> Vec<Placed> {
        let len = self.length(height);
        let (mut items, across) = match laid {
            Some((items, across, was)) if (len - was).abs() <= 0.01 => (items, across),
            _ => self.lay(ctx, len),
        };
        // Lines stack across the cell from its start edge (right for top-to-bottom text, left for
        // bottom-to-top); the vertical alignment moves them across it. In the middle they are also where
        // there is not enough room for them.
        let off = if self.align == VAlign::Center { (self.room - across) / 2.0 } else { lowered(self.align, self.room, across) };
        let (x, y) = match self.turn {
            TextDirection::Up => (self.x + off, self.top + len),
            _ => (self.x + self.room - off, self.top),
        };
        items.iter_mut().for_each(|it| it.turn(self.turn, x, y));
        items
    }
}

/// How long the lines laid out in `items` are without the room they didn't use: the length
/// turned text needs so that nothing wraps.
fn natural_length(items: &[Placed]) -> f32 {
    let mut len = 0.0f32;
    for it in items {
        let Placed::Lines { para, l0, l1, x, .. } = it else { continue };
        let indents = para.rp.indent_left.max(0.0) + para.rp.indent_right.max(0.0) + para.rp.indent_first.max(0.0);
        for l in para.lines.get(*l0..*l1).unwrap_or(&[]) {
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for v in &l.vis {
                lo = lo.min(v.x);
                hi = hi.max(v.x + v.w);
            }
            if l.vis.is_empty()
                && let (Some(a), Some(b)) = (l.xs.first(), l.xs.last())
            {
                (lo, hi) = (*a, *b);
            }
            let hy = l.hyphen.map_or(0.0, |h| h.2);
            if hi >= lo {
                len = len.max(x.max(0.0) + hi - lo + hy + indents);
            }
        }
    }
    // A little slack, so laying the text out again at this length doesn't wrap it.
    len + 0.5
}

/// The table's style with its based-on chain merged.
fn table_style(ctx: &Ctx, t: &Table) -> Option<TableStyleProps> {
    ctx.doc.styles.table_style(t.props.style.as_deref()?)
}

/// The table's default cell margins: its own, else its style's, else the defaults.
fn default_margins(t: &Table, style: Option<&TableStyleProps>) -> [f32; 4] {
    t.props.cell_insets.or(style.and_then(|s| s.parts.cell_insets)).unwrap_or(kition_doc_doc::table::CELL_MARGINS)
}

/// The width an object put in the paragraph at `path` has room for: its table cell, as wide as the
/// table's columns are stored, or the widest column of its section.
pub fn object_room(doc: &kition_doc_doc::Document, story: StoryRef, path: &kition_doc_doc::Path) -> f32 {
    let cell = path.cell().and_then(|(at, r, c)| {
        let t = doc.table(story, &at)?;
        let cell = t.rows.get(r)?.cells.get(c)?;
        let style = t.props.style.as_deref().and_then(|id| doc.styles.table_style(id));
        let margins = cell.props.insets.unwrap_or_else(|| default_margins(t, style.as_ref()));
        let width: f32 = t.grid.iter().skip(t.grid_col(r, c)).take(cell.span()).sum();
        (width > 0.0).then_some(width - margins[1] - margins[3])
    });
    let column = || {
        let section = path.0.first().filter(|_| story == StoryRef::Body).map_or(0, |block| doc.section_index_of(*block as usize));
        let columns = doc.sections().get(section).map(|(_, section)| section.column_boxes()).unwrap_or_default();
        columns.iter().map(|(_, width)| *width).fold(0.0, f32::max)
    };
    cell.unwrap_or_else(column).max(18.0)
}

/// The most paragraphs [`measure_table_columns`] lays out: a huge table is measured by its first
/// rows only, so AutoFit stays quick.
const MEASURE_BUDGET: usize = 4000;
/// The line length paragraphs are measured at: wide enough that nothing real wraps.
const MEASURE_WIDE: f32 = 15_840.0;
/// What an empty cell's text needs (about a paragraph mark), points.
const EMPTY_TEXT: f32 = 12.0;

/// What one paragraph needs: the longest run of text without a break opportunity (`min`) and
/// its longest line when nothing wraps (`max`), indents included.
fn measure_para(p: &kition_doc_doc::Paragraph, env: &crate::para::ParaEnv) -> (f32, f32) {
    use crate::para::ClKind;
    let pl = crate::para::layout_para(p, env);
    let rp = &pl.rp;
    let indents = rp.indent_left.max(0.0) + rp.indent_right.max(0.0) + rp.indent_first.max(0.0);
    let (mut word, mut min) = (0.0f32, 0.0f32);
    for c in &pl.clusters {
        match c.kind {
            ClKind::Text | ClKind::Object(_) => word += c.adv.max(0.0),
            ClKind::Marker => {}
            _ => {
                min = min.max(word);
                word = 0.0;
            }
        }
        if c.break_after {
            min = min.max(word);
            word = 0.0;
        }
    }
    min = min.max(word);
    let mut max = 0.0f32;
    for l in &pl.lines {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for k in l.c0..l.c1 {
            let (Some(c), Some(a), Some(b)) = (pl.clusters.get(k), l.cl_left(k), l.cl_right(k)) else { continue };
            lo = lo.min(a.min(b));
            if !matches!(c.kind, ClKind::Space | ClKind::Marker | ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak) {
                hi = hi.max(a.max(b));
            }
        }
        if hi > lo {
            max = max.max(hi - lo + l.hyphen.map_or(0.0, |h| h.2));
        }
    }
    let min = if min.is_finite() { min } else { 0.0 };
    let max = if max.is_finite() { max.max(min) } else { min };
    (min + indents, max + indents)
}

/// What each grid column of `t` needs for AutoFit to Contents, as (narrowest, widest) in points
/// with cell margins included: the narrowest fits each cell's longest word (text that can't
/// wrap), the widest fits every paragraph on one line. A cell spanning several columns spreads
/// what its columns lack over them. Paragraphs are laid out with the table style's formatting;
/// after [`MEASURE_BUDGET`] paragraphs the remaining rows are skipped.
pub fn measure_table_columns(doc: &kition_doc_doc::Document, t: &Table) -> Vec<(f32, f32)> {
    use kition_doc_doc::Block;
    let style = t.props.style.as_deref().and_then(|id| doc.styles.table_style(id));
    let margins_def = default_margins(t, style.as_ref());
    let inside = table_borders(t, style.as_ref()).inside_v;
    let ncols = t.cols().clamp(1, kition_doc_doc::table::MAX_COLS);
    let fields = crate::FieldCtx::default();
    let kern_marks = doc.kerns_punctuation();
    let mut cols = vec![(0.0f32, 0.0f32); ncols];
    // Cells spanning several columns: (first column, span, min, max), applied after the others.
    let mut spanned: Vec<(usize, usize, f32, f32)> = Vec::new();
    let mut budget = MEASURE_BUDGET;
    'rows: for (ri, row) in t.rows.iter().enumerate() {
        let mut g = row.props.columns_before;
        for cell in &row.cells {
            let span = cell.span();
            let margins = cell.props.insets.unwrap_or(margins_def);
            let spaced = spaced_sides(t, cell, (g == 0, g + span >= ncols), inside.as_ref());
            let side = margins[1].max(0.0) + margins[3].max(0.0) + spaced.0 + spaced.1;
            let text = style.as_ref().map(|st| region_text(st, region_of(t, style.as_ref(), ri, g, span, ncols)));
            let env = crate::para::ParaEnv {
                doc,
                width: MEASURE_WIDE,
                margins: (0.0, 0.0),
                label: None,
                fields: &fields,
                show_hidden: false,
                hide_deleted: false,
                table: text.as_ref(),
                proofing: false,
                exclusions: &[],
                eq_number: 0,
                grid_pitch: None,
                char_grid: None,
                vertical: false,
                upright: crate::para::Upright::default(),
                kern_marks,
                held: crate::para::Held::Cell,
                widths: &[],
                fitted: &[],
            };
            let (mut min, mut max) = (EMPTY_TEXT, EMPTY_TEXT);
            if cell.props.vmerge != VMerge::Continue && !cell.props.text_direction.is_turned() {
                for b in &cell.blocks {
                    match &**b {
                        Block::Para(p) => {
                            if budget == 0 {
                                break 'rows;
                            }
                            budget -= 1;
                            let (a, b) = measure_para(p, &env);
                            min = min.max(a);
                            max = max.max(b);
                        }
                        // A nested table keeps its own column widths.
                        Block::Table(inner) => {
                            let w: f32 = inner.grid.iter().filter(|w| w.is_finite()).map(|w| w.clamp(0.0, 1584.0)).sum();
                            min = min.max(w);
                            max = max.max(w);
                        }
                    }
                }
            }
            let (min, max) = ((min + side).min(1584.0), (max + side).min(1584.0));
            if span == 1 {
                if let Some(c) = cols.get_mut(g) {
                    c.0 = c.0.max(min);
                    c.1 = c.1.max(max);
                }
            } else {
                spanned.push((g, span, min, max));
            }
            g += span;
        }
    }
    for (g, span, min, max) in spanned {
        let Some(cs) = cols.get_mut(g..(g + span).min(ncols)) else { continue };
        if cs.is_empty() {
            continue;
        }
        let n = cs.len() as f32;
        let (have_min, have_max) = cs.iter().fold((0.0, 0.0), |(a, b), c| (a + c.0, b + c.1));
        for c in cs.iter_mut() {
            c.0 += ((min - have_min) / n).max(0.0);
            c.1 += ((max - have_max) / n).max(0.0);
            c.1 = c.1.max(c.0);
        }
    }
    // A column no cell starts in still needs room for its margins.
    let floor = margins_def[1].max(0.0) + margins_def[3].max(0.0) + EMPTY_TEXT;
    cols.iter_mut().for_each(|c| {
        c.0 = c.0.max(floor);
        c.1 = c.1.max(c.0);
    });
    cols
}

/// Column widths for AutoFit to Contents: every column gets its
/// widest content when that all fits in `avail`; otherwise each gets its narrowest plus a share
/// of the remaining room in proportion to how much wider its content would like to be. When
/// even the narrowest widths don't fit, the columns keep them (the table runs past the margin).
pub fn autofit_widths(cols: &[(f32, f32)], avail: f32) -> Vec<f32> {
    let clean = |v: f32| if v.is_finite() { v.clamp(0.0, 1584.0) } else { 0.0 };
    let cols: Vec<(f32, f32)> = cols.iter().map(|&(a, b)| (clean(a), clean(b).max(clean(a)))).collect();
    let avail = clean(avail);
    let (sum_min, sum_max) = cols.iter().fold((0.0f32, 0.0f32), |(a, b), c| (a + c.0, b + c.1));
    if sum_max <= avail {
        return cols.iter().map(|c| c.1).collect();
    }
    if sum_min >= avail || sum_max <= sum_min {
        return cols.iter().map(|c| c.0).collect();
    }
    let k = (avail - sum_min) / (sum_max - sum_min);
    cols.iter().map(|c| c.0 + (c.1 - c.0) * k).collect()
}

/// How far the first cell's text sits inside the table's left edge, and the last one's inside its right edge.
pub(crate) fn side_text_insets(ctx: &Ctx, t: &Table) -> (f32, f32) {
    let style = table_style(ctx, t);
    side_insets(t, style.as_ref())
}

/// How far the first row's text sits inside the table's edges: the first cell's left margin and the
/// last one's right margin, with the room between the table's border and the cells when there is
/// space between them.
fn side_insets(t: &Table, style: Option<&TableStyleProps>) -> (f32, f32) {
    let def = default_margins(t, style);
    let inside = table_borders(t, style).inside_v;
    let Some(row) = t.rows.first() else { return (def[1], def[3]) };
    let sides = |cell: Option<&Cell>, first: bool, last: bool| {
        let margins = cell.and_then(|c| c.props.insets).unwrap_or(def);
        let spaced = cell.map_or((0.0, 0.0), |c| spaced_sides(t, c, (first, last), inside.as_ref()));
        (margins[1] + spaced.0, margins[3] + spaced.1)
    };
    (sides(row.cells.first(), true, false).0, sides(row.cells.last(), false, true).1)
}

/// The space on each side of a cell (`w:tblCellSpacing`), points: two cells stand twice as far
/// apart, and with a space of 0 they touch, each with all of its borders. `None` when they share their borders.
fn cell_spacing(t: &Table) -> Option<f32> {
    t.props.cell_spacing.filter(|s| s.is_finite() && *s >= 0.0).map(|s| s.min(1584.0))
}

/// How far the spaced-out cells of `t` stand from the edges of their columns, left and right. The
/// table's own border is as far from the first and last cells as they are from one another.
fn column_spacing(t: &Table, (first, last): (bool, bool)) -> (f32, f32) {
    let s = cell_spacing(t).unwrap_or(0.0);
    (if first { 2.0 * s } else { s }, if last { 2.0 * s } else { s })
}

/// What `cell` takes of its columns besides its margins and text in a table with space between its
/// cells: the space and the cell's own borders (`inside`: the one the table gives it), left and
/// right. Nothing where cells share their borders.
fn spaced_sides(t: &Table, cell: &Cell, ends: (bool, bool), inside: Option<&Border>) -> (f32, f32) {
    if cell_spacing(t).is_none() {
        return (0.0, 0.0);
    }
    let (left, right) = column_spacing(t, ends);
    let own = cell.props.borders.as_ref();
    (left + visible_extent(own.and_then(|b| b.left.as_ref()).or(inside)), right + visible_extent(own.and_then(|b| b.right.as_ref()).or(inside)))
}

/// The style's borders, overlaid by the table's own side by side.
fn table_borders(t: &Table, style: Option<&TableStyleProps>) -> Borders {
    let mut borders = style.and_then(|s| s.parts.borders.clone()).unwrap_or_default();
    if let Some(own) = &t.props.borders {
        borders.overlay(own);
    }
    borders
}

/// A cell's borders from the table style's conditional regions it is in (`regions`: header row,
/// total row, first column, last column, row band, column band), later regions winning. Row
/// regions give their left/right edges at the table's sides and `inside_v` between cells; column
/// regions their top/bottom edges at the table's top and bottom and `between` between rows.
fn region_borders(p: &TableStyleParts, (ri, nrows): (usize, usize), (first_g, last_g): (bool, bool), regions: [bool; 6]) -> Borders {
    let [header, total, first_col, last_col, band, col_band] = regions;
    let row = |b: Option<Borders>| {
        b.map(|b| Borders {
            top: b.top,
            bottom: b.bottom,
            left: if first_g { b.left } else { b.inside_v.clone() },
            right: if last_g { b.right } else { b.inside_v },
            between: None,
            inside_v: None,
        })
    };
    let col = |b: Option<Borders>| {
        b.map(|b| Borders {
            top: if ri == 0 { b.top } else { b.between.clone() },
            bottom: if ri + 1 >= nrows { b.bottom } else { b.between },
            left: b.left,
            right: b.right,
            between: None,
            inside_v: None,
        })
    };
    let mut out = Borders::default();
    for (on, b) in [
        (col_band, col(p.col_band_borders.clone())),
        (band, row(p.band_borders.clone())),
        (first_col, col(p.first_col_borders.clone())),
        (last_col, col(p.last_col_borders.clone())),
        (header, row(p.header_borders.clone())),
        (total, row(p.total_borders.clone())),
    ] {
        if on && let Some(b) = b {
            out.overlay(&b);
        }
    }
    out
}

pub fn layout_table(ctx: &mut Ctx, story: StoryRef, t: &Table, path: &[u32], avail: f32, depth: usize) -> TableLayout {
    let pitch = ctx.grid_pitch;
    if !ctx.doc.settings.compat_flags.iter().any(|flag| flag == "adjustLineHeightInTable") {
        ctx.grid_pitch = None;
    }
    let result = layout_table_inner(ctx, story, t, path, avail, depth);
    ctx.grid_pitch = pitch;
    result
}

/// The most room a border takes, points: that of a triple line of the widest `.docx` border, 12 pt.
const MAX_EXTENT: f32 = 60.0;

/// [`borders::extent`] of a border that shows, else nothing.
fn visible_extent(border: Option<&Border>) -> f32 {
    border.filter(|b| b.is_visible()).map_or(0.0, |b| borders::extent(b).clamp(0.0, MAX_EXTENT))
}

/// The lines a cell's border draws along its edge from `a` to `b`: one about it, or several, which start
/// on a horizontal edge and stand about a vertical one. A wave starts on a horizontal edge too.
fn edge_rules(edge: Edge, a: (f32, f32), b: (f32, f32), border: Border) -> Vec<Placed> {
    let flat = matches!(edge, Edge::Top | Edge::Bottom);
    if borders::several(&border) {
        let (side, along) = if flat { (a.1, (a.0, b.0)) } else { (a.0 - borders::extent(&border) / 2.0, (a.1, b.1)) };
        return borders::rules(edge, side, along, (None, None), &border);
    }
    let down = if flat { crate::wave_height(&border) / 2.0 } else { 0.0 };
    vec![Placed::Rule { x0: a.0, y0: a.1 + down, x1: b.0, y1: b.1 + down, border }]
}

fn layout_table_inner(ctx: &mut Ctx, story: StoryRef, t: &Table, path: &[u32], avail: f32, depth: usize) -> TableLayout {
    let style = table_style(ctx, t);
    let parts = style.as_ref().map(|s| &s.parts);
    // Cell text formatting per region, built once per table.
    let mut cell_text: Vec<(Region, CellText)> = Vec::new();
    let ncols = t.cols().max(1);
    // Column widths.
    let mut grid: Vec<f32> = if t.grid.len() == ncols {
        t.grid
            .iter()
            .map(|w| match *w {
                w if !w.is_finite() => 72.0,
                // A column stored without a width still shows; a narrow one keeps its own.
                w if w <= 0.0 => 4.0,
                w => w,
            })
            .collect()
    } else {
        vec![avail / ncols as f32; ncols]
    };
    let mut total: f32 = grid.iter().sum();
    let margins_def = default_margins(t, style.as_ref());
    let indent = t.props.indent.unwrap_or(0.0);
    // A table's room is measured to its borders, a cell margin outside the text column on each
    // side: a percentage width is a share of that, and a table with no width of its own fits in
    // it from its indent.
    let (inset_left, inset_right) = side_insets(t, style.as_ref());
    let outside = inset_left.max(0.0) + inset_right.max(0.0);
    // A table in a cell is between the sides of the cell's text, its borders with it.
    let tborders = table_borders(t, style.as_ref());
    let in_cell = ctx.held == crate::para::Held::Cell;
    let sides = (borders::half(tborders.left.as_ref()), borders::half(tborders.right.as_ref()));
    let room = if in_cell { avail - sides.0 - sides.1 } else { avail + outside };
    let target = match (t.props.width_pct, t.props.width) {
        (Some(p), _) if p > 0.0 => Some(room * p / 100.0),
        (_, Some(w)) if w > 0.0 => Some(w),
        _ => None,
    };
    // The columns of a fixed table are its grid's, whatever width the table asks for in points.
    if let Some(tw) = target.filter(|_| !t.props.fixed || t.props.width_pct.is_some()) {
        let k = tw / total.max(1.0);
        grid.iter_mut().for_each(|w| *w *= k);
        total = tw;
    }
    if !t.props.fixed {
        // Measuring lays paragraphs out once more; it mustn't count their equations twice.
        let eq_count = ctx.eq_count;
        let content = column_content(ctx, t, style.as_ref(), depth);
        ctx.eq_count = eq_count;
        if is_automatic(t) && in_cell && t.grid.len() == ncols {
            // In a cell it has the columns the file stores, each with room for its longest word.
            for (w, (lo, _)) in grid.iter_mut().zip(content.unwrap_or_default()) {
                *w = w.max(lo);
            }
            narrow(&mut grid, (room - indent).max(total), outside);
        } else if is_automatic(t) {
            if let Some(content) = content {
                share_room(&mut grid, &content, avail);
                // Never wider than the room it had, however long an unbreakable word.
                narrow(&mut grid, (room - indent).max(total), outside);
            }
        } else {
            let content = content.unwrap_or_else(|| vec![(outside, outside); ncols]);
            fit_columns(&mut grid, &content, t, (room - indent, outside), target);
        }
        total = grid.iter().sum();
    }
    let mut colx = Vec::with_capacity(ncols + 1);
    let mut acc = 0.0;
    for w in &grid {
        colx.push(acc);
        acc += w;
    }
    colx.push(acc);
    // With space between them, the cells have all their borders to themselves, and the table one of
    // its own around them.
    let spaced = cell_spacing(t).is_some();
    let gap = cell_spacing(t).unwrap_or(0.0) * 2.0;
    let pal = ctx.doc.palette();
    // The first cell's text lines up with the margin (plus the table's indent) in every
    // compatibility mode, the border a cell margin outside it. In a cell it is the border that is at the
    // side of the cell's text, and a cell margin past it at the right side.
    let x = match t.props.align {
        Some(Align::Center) => (avail - total) / 2.0,
        Some(Align::Right) if in_cell => avail - total + inset_right.max(sides.1),
        Some(Align::Right) => avail - total,
        _ if in_cell => indent + sides.0,
        _ => indent - inset_left,
    };
    let nrows = t.rows.len();
    let header_rows = t.props.look.header_row;
    // First pass: lay out every cell's content.
    struct CellBox {
        items: Vec<Placed>,
        h: f32,
        x: f32,
        w: f32,
        vertical_align: VAlign,
        fill: Option<Rgb>,
        borders: Borders,
        vmerge: VMerge,
        margins: [f32; 4],
        g: usize,
        span: usize,
        /// Turned text: `items` are still in the turned frame (placed in the second pass).
        turned: Option<Turned>,
        /// See [`RowLayout::edges`].
        edges: (f32, f32),
    }
    let mut rows: Vec<Vec<CellBox>> = Vec::with_capacity(nrows);
    let mut heights: Vec<f32> = Vec::with_capacity(nrows);
    // The room each row's bottom borders take at its foot (without space between rows, the last row's).
    let mut ends = vec![0.0f32; nrows];
    // See [`RowLayout::edges`].
    let mut parted = vec![(0.0f32, 0.0f32); nrows];
    // See [`TableLayout::beyond`].
    let mut beyond = if spaced { (borders::half(tborders.left.as_ref()), borders::half(tborders.right.as_ref())) } else { (0.0, 0.0) };
    // The room the bottom borders of the row above take: the grid columns each runs from and to.
    let mut borders_above: Vec<(usize, usize, f32)> = Vec::new();
    for (ri, row) in t.rows.iter().enumerate() {
        let mut borders_below = Vec::new();
        let mut g = row.props.columns_before;
        let mut cells = Vec::with_capacity(row.cells.len());
        // A deleted row is not in the document without markup, as deleted text is not.
        if ctx.opts.hide_deleted && row.wrap.iter().any(|w| w.kind() == kition_doc_doc::WrapperKind::Deleted) {
            heights.push(0.0);
            rows.push(cells);
            continue;
        }
        let mut rh = 0.0f32;
        // The tallest cell margins plus border bands in the row.
        let mut row_insets = 0.0f32;
        // The bottom border, below the row's text.
        let mut row_end = 0.0f32;
        // Cells of turned text that take the height the others give the row.
        let mut waiting = Vec::new();
        let mut edges = (0.0f32, 0.0f32);
        let is_header = header_rows && ri == 0;
        let is_total = t.props.look.total_row && ri + 1 == nrows && nrows > 1;
        let band = banded(t, style.as_ref(), ri);
        // The cells of a row start their text at one height: below the tallest top margin of all.
        let top = row.cells.iter().map(|cell| cell.props.insets.unwrap_or(margins_def)[0]).fold(0.0f32, f32::max);
        for (ci, cell) in row.cells.iter().enumerate() {
            let span = cell.span();
            let x0 = colx.get(g).copied().unwrap_or(acc);
            let x1 = colx.get((g + span).min(ncols)).copied().unwrap_or(acc);
            let margins = cell.props.insets.unwrap_or(margins_def);
            let mut fill = cell.props.shading.as_ref();
            let region = region_of(t, style.as_ref(), ri, g, span, ncols);
            let (_, _, first_col, last_col, _, col_band) = region;
            // Conditional formatting, later regions winning (ECMA-376 §17.7.6): whole table,
            // column bands, row bands, first/last column, header/total row.
            if let Some(p) = parts {
                let row_fill = if is_header {
                    p.header_fill.as_ref()
                } else if is_total {
                    p.total_fill.as_ref()
                } else {
                    None
                };
                let col_fill = if first_col {
                    p.first_col_fill.as_ref()
                } else if last_col {
                    p.last_col_fill.as_ref()
                } else {
                    None
                };
                fill = fill
                    .or(row_fill)
                    .or(col_fill)
                    .or(if band { p.band_fill.as_ref() } else { None })
                    .or(if col_band { p.col_band_fill.as_ref() } else { None })
                    .or(p.fill.as_ref());
            }
            let fill = pal.opt(fill);
            if let Some(st) = &style
                && !cell_text.iter().any(|(r, _)| *r == region)
            {
                cell_text.push((region, region_text(st, region)));
            }
            let text = cell_text.iter().find(|(r, _)| *r == region).map(|(_, c)| c);
            let mut cpath = path.to_vec();
            cpath.push(ri as u32);
            cpath.push(ci as u32);
            // Effective borders: cell > table (outer vs inside).
            let tb = &tborders;
            let edge = |own: Option<Border>, outer: bool, outer_b: &Option<Border>, inner_b: &Option<Border>| {
                own.or_else(|| if outer { outer_b.clone() } else { inner_b.clone() })
            };
            let cb = cell.props.borders.clone().unwrap_or_default();
            let (first_g, last_g) = (g == 0, g + span >= ncols);
            // Whether the cell shares its top, bottom, left and right borders with the table.
            let outer = [ri == 0, ri + 1 == nrows, first_g, last_g].map(|at_edge| at_edge && !spaced);
            let rb = parts
                .map(|p| region_borders(p, (ri, nrows), (first_g, last_g), [is_header, is_total, first_col, last_col, band, col_band]))
                .unwrap_or_default();
            let mut borders = Borders {
                top: edge(cb.top.or_else(|| rb.top.clone()), outer[0], &tb.top, &tb.between),
                bottom: edge(cb.bottom.or_else(|| rb.bottom.clone()), outer[1], &tb.bottom, &tb.between),
                left: edge(cb.left.or_else(|| if first_g { rb.left.clone() } else { rb.inside_v.clone() }), outer[2], &tb.left, &tb.inside_v),
                right: edge(cb.right.or_else(|| if last_g { rb.right.clone() } else { rb.inside_v.clone() }), outer[3], &tb.right, &tb.inside_v),
                between: None,
                inside_v: None,
            };
            if is_total
                && parts.is_none_or(|p| p.total_borders.as_ref().is_none_or(|b| b.top.is_none()))
                && let Some(b) = parts.and_then(|p| p.total_border_top.clone())
            {
                borders.top = Some(b);
            }
            // A cell of its own stands inside its columns, its borders inside it.
            let halves = [borders.left.as_ref(), borders.right.as_ref()].map(|b| visible_extent(b) / 2.0);
            if outer[2] {
                beyond.0 = beyond.0.max(halves[0]);
            }
            if outer[3] {
                beyond.1 = beyond.1.max(halves[1]);
            }
            let (x0, x1, margins) = if spaced {
                let (left, right) = column_spacing(t, (first_g, last_g));
                let (left, right) = (left + halves[0], right + halves[1]);
                // Columns too narrow for the space keep a little of the cell.
                let k = ((x1 - x0 - 4.0).max(0.0) / (left + right).max(0.01)).min(1.0);
                (x0 + left * k, x1 - right * k, [margins[0], margins[1] + halves[0], margins[2], margins[3] + halves[1]])
            } else {
                // The half of a border that stands in the cell is part of its margin.
                (x0, x1, [margins[0], margins[1].max(halves[0]), margins[2], margins[3].max(halves[1])])
            };
            let cw = (x1 - x0 - margins[1] - margins[3]).max(4.0);
            // The cell's text keeps clear of its top border (and the last row's, or that of any
            // row standing apart, of its bottom border): the border sits on top of the cell margin, a double or triple line taking
            // its whole extent (a double-bordered table ends 1.5 pt lower).
            // The wider of its top border and the bottom borders above it shows.
            let band_t = visible_extent(borders.top.as_ref());
            let band_t = borders_above.iter().filter(|(from, to, _)| *from < g + span && g < *to).fold(band_t, |band, above| band.max(above.2));
            let band_b = if spaced || ri + 1 == nrows { visible_extent(borders.bottom.as_ref()) } else { 0.0 };
            let insets = top + margins[2] + band_t + band_b;
            let turn = cell.props.text_direction;
            let mut turned = None;
            let (items, h) = if cell.props.vmerge == VMerge::Continue {
                (Vec::new(), 0.0)
            } else if turn.is_turned() {
                // Turned text: its lines run along the cell's height. A row height, exact or at
                // least, sets their length, longer text wrapping; otherwise they get the length the
                // text needs unwrapped and the row grows to fit (the second pass lays them out again
                // if the row ends up taller).
                let snap = (ctx.counters.clone(), ctx.eq_count);
                let len = match (row.props.height, row.props.height_rule) {
                    (Some(h), HeightRule::Exact | HeightRule::AtLeast) if h > 0.0 => (h - insets).clamp(4.0, TURNED_LIMIT),
                    _ => {
                        let probe = layout_box(ctx, story, &cell.blocks, &cpath, TURNED_MAX, text, depth, None, None).items;
                        (ctx.counters, ctx.eq_count) = (snap.0.clone(), snap.1);
                        natural_length(&probe).clamp(4.0, TURNED_MAX)
                    }
                };
                let BoxLayout { items, height, floats_bottom, .. } = layout_box(ctx, story, &cell.blocks, &cpath, len, text, depth, None, None);
                let across = height.max(floats_bottom);
                turned = Some(Turned { turn, len, across, snap, region, ci, top: top + band_t });
                (items, len)
            } else {
                let reach = CellEdges { left: margins[1], right: margins[3], top: top + band_t };
                let BoxLayout { mut items, height, floats_bottom, .. } =
                    layout_box(ctx, story, &cell.blocks, &cpath, cw, text, depth, None, Some(reach));
                for it in &mut items {
                    it.translate(x0 + margins[1], top + band_t);
                }
                // The cell grows to hold its floating tables.
                (items, height.max(floats_bottom))
            };
            let h = h + insets;
            let sets_height = row.props.height.is_some_and(|height| height > 0.0);
            if turned.is_some() && !sets_height && cell.props.vmerge == VMerge::None && is_all_east_asian(cell) {
                waiting.push(cells.len());
            } else if cell.props.vmerge != VMerge::Restart {
                rh = rh.max(h);
            }
            row_insets = row_insets.max(insets);
            row_end = row_end.max(band_b);
            // A part of the row that ends on a page has its bottom border inside it.
            let cell_edges = (top + band_t, margins[2] + visible_extent(borders.bottom.as_ref()));
            edges = (edges.0.max(cell_edges.0), edges.1.max(cell_edges.1));
            if !spaced {
                borders_below.push((g, g + span, visible_extent(borders.bottom.as_ref())));
            }
            cells.push(CellBox {
                items,
                h,
                x: x0,
                w: x1 - x0,
                vertical_align: cell.props.vertical_align,
                fill,
                borders,
                vmerge: cell.props.vmerge,
                margins,
                g,
                span,
                turned,
                edges: cell_edges,
            });
            g += span;
        }
        // Turned East Asian text wraps at the height the row's other cells give it; the row is higher only
        // where that is too low for the text to fit across the cell.
        let others = rh;
        for at in waiting {
            let Some(c) = cells.get_mut(at) else { continue };
            let Some((tn, cell)) = c.turned.as_mut().and_then(|tn| row.cells.get(tn.ci).map(|cell| (tn, cell))) else { continue };
            let (natural, insets) = (tn.len, c.h - tn.len);
            let room = (c.w - c.margins[1] - c.margins[3]).max(0.0);
            let mut cpath = path.to_vec();
            cpath.extend([ri as u32, tn.ci as u32]);
            let text = cell_text.iter().find(|(region, _)| *region == tn.region).map(|(_, text)| text);
            let mut len = if others > 0.0 { (others - insets).clamp(4.0, natural.max(4.0)) } else { natural };
            while len < natural {
                let now = (std::mem::replace(&mut ctx.counters, tn.snap.0.clone()), std::mem::replace(&mut ctx.eq_count, tn.snap.1));
                let b = layout_box(ctx, story, &cell.blocks, &cpath, len, text, depth, None, None);
                (ctx.counters, ctx.eq_count) = now;
                let across = b.height.max(b.floats_bottom);
                if across <= room + 0.01 {
                    (c.items, tn.len, tn.across) = (b.items, len, across);
                    break;
                }
                // As much longer as its lines are too many, and a little: a few rounds at most.
                len = (len * (across / room.max(1.0)).max(1.1)).min(natural);
            }
            c.h = tn.len + insets;
            rh = rh.max(c.h);
        }
        // The cells' top and bottom margins and border bands add to an at-least row height:
        // a 30pt row with 5pt margins and 0.5pt borders is 40.5pt tall even when its text needs less.
        let rh = match (row.props.height, row.props.height_rule) {
            (Some(h), HeightRule::Exact) if h > 0.0 => h + row_end,
            (Some(h), _) if h > 0.0 => rh.max(h + row_insets).max(4.0),
            _ => rh.max(4.0),
        };
        heights.push(rh);
        ends[ri] = row_end;
        parted[ri] = edges;
        rows.push(cells);
        borders_above = borders_below;
    }
    let mut own = heights.clone();
    // Vertically merged cells: grow the last row of the merge if the content is taller.
    for ri in 0..rows.len() {
        let restarts: Vec<(usize, f32, usize)> =
            rows.get(ri).map(|r| r.iter().filter(|c| c.vmerge == VMerge::Restart).map(|c| (c.g, c.h, c.span)).collect()).unwrap_or_default();
        for (g, h, _) in restarts {
            let mut end = ri;
            while rows.get(end + 1).is_some_and(|r| r.iter().any(|c| c.g == g && c.vmerge == VMerge::Continue)) {
                end += 1;
            }
            let have: f32 = heights.get(ri..=end).map(|s| s.iter().sum()).unwrap_or(0.0) + gap * (end - ri) as f32;
            if h > have
                && let Some(last) = heights.get_mut(end)
            {
                *last += h - have;
            }
        }
    }
    // A row is as tall of its own as the merged cells whose text is not shared out over their rows need it.
    for (ri, row) in rows.iter().enumerate() {
        for c in row.iter().filter(|c| spaced && c.vmerge == VMerge::Restart) {
            let mut end = ri;
            while rows.get(end + 1).is_some_and(|r| r.iter().any(|below| below.g == c.g && below.vmerge == VMerge::Continue)) {
                end += 1;
            }
            let above: f32 = heights.get(ri..end).map_or(0.0, |above| above.iter().sum::<f32>()) + gap * (end - ri) as f32;
            if let (Some(own), Some(height)) = (own.get_mut(end), heights.get(end)) {
                *own = own.max(c.h - above).min(*height);
            }
        }
    }
    // Grid columns holding a vertical-merge continuation, per row.
    let cont: Vec<Vec<usize>> = t
        .rows
        .iter()
        .map(|r| {
            let mut gx = 0;
            r.cells
                .iter()
                .filter_map(|x| {
                    let g = gx;
                    gx += x.span();
                    (x.props.vmerge == VMerge::Continue).then_some(g)
                })
                .collect()
        })
        .collect();
    // Second pass: place cells with their row height, fills and borders.
    let mut out = Vec::with_capacity(rows.len());
    for (ri, cells) in rows.into_iter().enumerate() {
        let rh = heights.get(ri).copied().unwrap_or(0.0);
        let mut items = Vec::new();
        let (mut merged, mut aligned, mut frame) = (Vec::new(), Vec::new(), Vec::new());
        for (ci, c) in cells.into_iter().enumerate() {
            // A restart cell spans several rows: its height is their sum.
            let mut span_h = rh;
            let mut k = ri + 1;
            if c.vmerge == VMerge::Restart {
                while cont.get(k).is_some_and(|v| v.contains(&c.g)) {
                    span_h += gap + heights.get(k).copied().unwrap_or(0.0);
                    k += 1;
                }
            }
            let rect = Rect::new(c.x, 0.0, c.w, span_h);
            if c.vmerge != VMerge::Continue
                && let Some(f) = c.fill
            {
                frame.push((items.len(), Frame::Area));
                items.push(Placed::Fill { rect, color: f });
            }
            let mut dy = lowered(c.vertical_align, span_h, c.h);
            let mut cell_items = c.items;
            let mut sideways = None;
            if let Some(tn) = c.turned {
                dy = 0.0;
                let text = Sideways {
                    story,
                    path: path.iter().copied().chain([ri as u32, tn.ci as u32]).collect(),
                    blocks: t.rows.get(ri).and_then(|r| r.cells.get(tn.ci)).map(|cell| cell.blocks.clone()).unwrap_or_default(),
                    text: cell_text.iter().find(|(r, _)| *r == tn.region).map(|(_, c)| c.clone()),
                    depth,
                    turn: tn.turn,
                    before: tn.snap,
                    x: c.x + c.margins[1],
                    room: (c.w - c.margins[1] - c.margins[3]).max(0.0),
                    align: c.vertical_align,
                    top: tn.top,
                    insets: c.h - tn.len,
                    width: c.w,
                    height: span_h,
                    grid: ctx.grid_pitch,
                };
                // (Laid out again if the row grew.)
                cell_items = text.set(ctx, span_h, Some((cell_items, tn.across, tn.len)));
                sideways = Some(Arc::new(text));
            }
            let first = items.len();
            for mut it in cell_items {
                it.translate(0.0, dy);
                items.push(it);
            }
            if sideways.is_none() && c.vertical_align != VAlign::Top {
                aligned.push(Aligned { items: first..items.len(), height: c.h, down: dy, align: c.vertical_align });
            }
            let b = &c.borders;
            let (x0, x1, y0, y1) = (c.x, c.x + c.w, 0.0, rh);
            // Lines have flat ends: a horizontal one runs on to the far side of the vertical line it
            // meets, so the corner between them is closed, and ends at the edge where there is none.
            let (from, to) = (x0 - borders::half(b.left.as_ref()), x1 + borders::half(b.right.as_ref()));
            // The upright ones stop at the inner side of several lines and of a wave.
            let several = |b: Option<&Border>| visible_extent(b.filter(|b| borders::several(b) || crate::wave_height(b) > 0.0));
            let below = several(b.bottom.as_ref());
            if !spaced && k > ri + 1 {
                let edge = |edge: Edge, b: &Option<Border>, y: f32| {
                    b.clone().filter(Border::is_visible).map_or_else(Vec::new, |b| edge_rules(edge, (from, y), (to, y), b))
                };
                merged.push(Merged {
                    rows: k - ri,
                    cell: ci,
                    items: first..items.len(),
                    filled: c.fill.is_some(),
                    height: c.h,
                    down: dy,
                    align: c.vertical_align,
                    edges: c.edges,
                    rules: [edge(Edge::Top, &b.top, 0.0), edge(Edge::Bottom, &b.bottom, -below)],
                    sideways,
                });
            }
            let top_vis = c.vmerge != VMerge::Continue;
            let above = if top_vis { several(b.top.as_ref()) } else { 0.0 };
            // (The last row holds its bottom border's lines; another row's stand in the row below.)
            let last_of_merge = c.vmerge == VMerge::None || !cont.get(ri + 1).is_some_and(|v| v.contains(&c.g));
            let foot = match ends.get(ri) {
                _ if !last_of_merge => y1,
                Some(end) if spaced => y1 - end,
                _ if ri + 1 == nrows => y1 - below,
                _ => y1,
            };
            // A cell merged with the one above runs on through the space between them.
            let y0 = if top_vis { y0 } else { y0 - gap };
            let mut edge = |edge: Edge, a: (f32, f32), z: (f32, f32), border: &Option<Border>| {
                let Some(border) = border.clone().filter(Border::is_visible) else { return };
                for line in edge_rules(edge, a, z, border) {
                    let part = match (edge, &line) {
                        (Edge::Top, _) => Frame::Top,
                        (Edge::Bottom, Placed::Rule { y0, .. }) => Frame::Foot(y0 - foot - below),
                        _ => Frame::Side(below),
                    };
                    frame.push((items.len(), part));
                    items.push(line);
                }
            };
            if top_vis {
                edge(Edge::Top, (from, y0), (to, y0), &b.top);
            }
            if last_of_merge {
                edge(Edge::Bottom, (from, foot), (to, foot), &b.bottom);
            }
            edge(Edge::Left, (x0, y0 + above), (x0, foot), &b.left);
            edge(Edge::Right, (x1, y0 + above), (x1, foot), &b.right);
            frame.push((items.len(), Frame::Area));
            items.push(Placed::Cell { rect: Rect::new(c.x, 0.0, c.w, rh), table: kition_doc_doc::Path(path.to_vec()), row: ri, cell: ci, story });
        }
        let (edges, own) = (parted.get(ri).copied().unwrap_or_default(), own.get(ri).copied().unwrap_or(rh));
        out.push(RowLayout { height: rh, edges, own, merged, aligned, frame, items });
    }
    // The space between the cells opens above every row and below the last, inside the table's border.
    if spaced {
        let (above, below) = (visible_extent(tborders.top.as_ref()), visible_extent(tborders.bottom.as_ref()));
        let last = out.len().saturating_sub(1);
        for (ri, row) in out.iter_mut().enumerate() {
            let lead = gap + if ri == 0 { above } else { 0.0 };
            for it in &mut row.items {
                it.translate(0.0, lead);
            }
            row.aligned.iter_mut().for_each(|cell| cell.height += lead);
            row.height += lead + if ri == last { gap + below } else { 0.0 };
            row.own = row.height;
            row.edges.0 += lead;
            let (from, to) = (-borders::half(tborders.left.as_ref()), total + borders::half(tborders.right.as_ref()));
            let foot = row.height - if ri == last { below } else { 0.0 };
            let edges = [
                (Edge::Top, (from, 0.0), (to, 0.0), &tborders.top, ri == 0),
                (Edge::Bottom, (from, foot), (to, foot), &tborders.bottom, ri == last),
                (Edge::Left, (0.0, 0.0), (0.0, foot), &tborders.left, true),
                (Edge::Right, (total, 0.0), (total, foot), &tborders.right, true),
            ];
            for (edge, a, b, border, _) in edges.into_iter().filter(|e| e.4) {
                if let Some(border) = border.clone().filter(Border::is_visible) {
                    row.items.extend(edge_rules(edge, a, b, border));
                }
            }
        }
    }
    TableLayout { x, width: total, beyond, rows: out }
}

/// Split a row at `end` (points below the row's top) so the part above fits on this page.
/// Paragraph lines break between lines; fills, vertical rules and cell areas are cut; the
/// rest moves up to the top of the continuation. The text of a cell aligned to the middle or the bottom is
/// in the middle or at the bottom of the part above where all of it is there, and from the top on in both
/// parts where it is not. `None` when no line fits above the cut.
pub fn split_row(row: &RowLayout, end: f32) -> Option<(RowLayout, RowLayout)> {
    part_row(row, end, false)
}

/// [`split_row`]. `fresh`: no page has more room for the row than this one, which takes at least its first line
/// or object.
pub(crate) fn part_row(row: &RowLayout, end: f32, fresh: bool) -> Option<(RowLayout, RowLayout)> {
    let row = &*row.topped();
    if end <= 0.0 || end >= row.height {
        return None;
    }
    // The part above ends below its text with the margins and borders a row ends with.
    let cut = Cut::new(&row.items, end - row.edges.1, fresh);
    let (kept, mut first_moved) = measure_cut(&row.items, cut);
    // Every cell with text keeps at least its first line above the cut, or the row moves on
    // whole: one cell's text is not left alone on the next page.
    if kept.is_none() || (!fresh && !starts_above(row, cut)) {
        return None;
    }
    // Every line fits and only a nested table's cell runs past the cut (a floating table's
    // fixed-height row, say): split there rather than move the whole row on. A row that is just
    // taller than its text moves on whole.
    let own_depth = cell_depth(&row.items);
    let nested_past_cut = firsts(&row.items)
        .any(|(_, it)| matches!(it, Placed::Cell { rect, table, .. } if Some(table.0.len()) > own_depth && rect.bottom() > cut.at + 0.01));
    if first_moved == f32::MAX && nested_past_cut {
        first_moved = cut.at;
    }
    if first_moved == f32::MAX {
        return None;
    }
    // The continuation starts as the row does, with its top margins and borders.
    let shift = (first_moved - row.edges.0).max(0.0);
    Some(divide_row(row, cut, end, shift))
}

/// Whether the first line of every cell of `row` is above the cut.
fn starts_above(row: &RowLayout, cut: Cut) -> bool {
    let own_depth = cell_depth(&row.items);
    // Where each cell's items end: its area is the last of them.
    let areas = firsts(&row.items).filter(|(_, it)| matches!(it, Placed::Cell { table, .. } if Some(table.0.len()) == own_depth));
    let ends: Vec<usize> = areas.map(|(k, _)| k + 1).chain([row.items.len()]).collect();
    std::iter::once(&0).chain(&ends).zip(&ends).all(|(start, end)| {
        let lines = pieces(row.items.get(*start..*end).unwrap_or(&[])).filter_map(|piece| match piece.first()? {
            Placed::Lines { para, l0, l1, y, turn, .. } if l1 > l0 && !turn.is_turned() => Some((*y, y + para.lines.get(*l0)?.height)),
            _ => None,
        });
        lines.reduce(|a, b| if b.0 < a.0 { b } else { a }).is_none_or(|(_, bottom)| bottom <= cut.at + 0.01)
    })
}

/// `row`, whose cells all have their text at their tops, above and below a page's foot (see [`divide`]), the
/// text that is all above it aligned in its cell there. What is below starts `shift` higher.
fn divide_row(row: &RowLayout, cut: Cut, end: f32, shift: f32) -> (RowLayout, RowLayout) {
    let part = |height: f32| RowLayout { height, own: height, edges: row.edges, ..Default::default() };
    let (mut a, mut b) = (part(end), part((row.height - shift).max(4.0)));
    let (mut frame, mut aligned) = (row.frame.iter().peekable(), row.aligned.iter().filter(|cell| !cell.items.is_empty()).peekable());
    let mut from = 0;
    while let Some(first) = row.items.get(from) {
        if let Some((_, edge)) = frame.next_if(|(item, _)| *item == from) {
            a.frame.push((a.items.len(), *edge));
            a.items.push(edge.above(first, end));
            b.frame.push((b.items.len(), *edge));
            let mut rest = first.clone();
            edge.grown(&mut rest, b.height - row.height);
            b.items.push(rest);
            from += 1;
            continue;
        }
        let cell = aligned.next_if(|cell| cell.items.start == from);
        let next = frame.peek().map_or(row.items.len(), |(item, _)| *item);
        let next = cell.map_or_else(|| aligned.peek().map_or(next, |cell| cell.items.start.min(next)), |cell| cell.items.end);
        let next = next.clamp(from + 1, row.items.len());
        let (mut above, below) = divide(row.items.get(from..next).unwrap_or(&[]), cut, end, shift);
        if let Some(cell) = cell.filter(|_| below.is_empty()) {
            let down = lowered(cell.align, end, cell.height);
            above.iter_mut().for_each(|it| it.translate(0.0, down));
        }
        a.items.extend(above);
        b.items.extend(below);
        from = next;
    }
    (a, b)
}

/// The pieces `items` are shared out by where a row goes on on another page: the lines of a paragraph, a shading,
/// a border, a cell's area, or an object with all that is drawn for it and its text.
fn pieces(items: &[Placed]) -> impl Iterator<Item = &[Placed]> {
    let mut rest = items;
    std::iter::from_fn(move || {
        let (piece, after) = rest.split_at(rest.first()?.inside().saturating_add(1).min(rest.len()));
        rest = after;
        Some(piece)
    })
}

/// The first item of each piece of `items`, and where it is among them: not what is in an object.
fn firsts(items: &[Placed]) -> impl Iterator<Item = (usize, &Placed)> {
    let mut next = 0;
    pieces(items).filter_map(move |piece| {
        let at = next;
        next += piece.len();
        Some((at, piece.first()?))
    })
}

/// From where to where down a cell `it` reaches, when it stays in one piece: an object, or turned text.
fn extent(it: &Placed) -> Option<(f32, f32)> {
    let rect = match it {
        Placed::Lines { .. } => it.turned_bounds()?,
        Placed::Whole { rect, .. }
        | Placed::Image { rect, .. }
        | Placed::Shape { rect, .. }
        | Placed::Graphic { rect, .. }
        | Placed::Object { rect, .. }
        | Placed::Warp { rect, .. }
        | Placed::Flat { rect, .. }
        | Placed::Spun { rect, .. }
        | Placed::Clip { rect, .. } => *rect,
        Placed::Fill { .. } | Placed::Rule { .. } | Placed::Cell { .. } => return None,
    };
    Some((rect.y, rect.bottom()))
}

/// Where the items of a row or of a merged cell are parted: what ends above `at` stays.
#[derive(Clone, Copy)]
pub(crate) struct Cut {
    at: f32,
    /// Where the first of them starts, on a page no other has more room than: it stays however tall it is.
    first: Option<f32>,
}

impl Cut {
    /// `fresh`: no page has more room for `items` than this one.
    pub(crate) fn new(items: &[Placed], at: f32, fresh: bool) -> Cut {
        let starts = pieces(items).filter_map(|piece| match piece.first()? {
            it @ Placed::Lines { y, .. } => Some(it.turned_bounds().map_or(*y, |r| r.y)),
            it => extent(it).map(|(top, _)| top),
        });
        Cut { at, first: starts.filter(|_| fresh).reduce(f32::min) }
    }
    fn keeps(self, top: f32, bottom: f32) -> bool {
        bottom <= self.at + 0.01 || self.first.is_some_and(|first| top <= first + 0.01)
    }
}

/// The lowest bottom of the lines and objects of `items` that stay above `cut`, and the top of the first
/// that do not (`f32::MAX`: all do).
pub(crate) fn measure_cut(items: &[Placed], cut: Cut) -> (Option<f32>, f32) {
    let mut first_moved = f32::MAX;
    let mut kept: Option<f32> = None;
    // Whether it stays.
    let mut share = |top: f32, bottom: f32| {
        let stays = cut.keeps(top, bottom);
        if stays {
            kept = Some(kept.map_or(bottom, |kept| kept.max(bottom)));
        } else {
            first_moved = first_moved.min(top);
        }
        stays
    };
    for (_, it) in firsts(items) {
        if let Some((top, bottom)) = extent(it) {
            share(top, bottom);
        } else if let Placed::Lines { para, l0, l1, y, .. } = it {
            let lines = para.lines.get(*l0..*l1).unwrap_or(&[]);
            let from = y - lines.first().map_or(0.0, |line| line.top);
            // One that does not stay takes those after it along.
            let _ = lines.iter().all(|line| share(from + line.top, from + line.top + line.height));
        }
    }
    (kept, first_moved)
}

/// How tall the part of `row` is that stays above `end`: down to its last line there, with the margins and
/// borders a row ends with, and no lower than `end`.
pub(crate) fn part_height(row: &RowLayout, end: f32, fresh: bool) -> f32 {
    let row = &*row.topped();
    let cut = end - row.edges.1;
    let own_depth = cell_depth(&row.items);
    let nested = firsts(&row.items).filter_map(|(_, it)| match it {
        Placed::Cell { rect, table, .. } if Some(table.0.len()) > own_depth && rect.y < cut => Some(rect.bottom().min(cut)),
        _ => None,
    });
    let kept = measure_cut(&row.items, Cut::new(&row.items, cut, fresh)).0;
    nested.chain(kept).reduce(f32::max).map_or(end, |bottom| (bottom + row.edges.1).min(end))
}

/// How deep the table of the cells among `items` is, of those nested in them the outermost.
fn cell_depth(items: &[Placed]) -> Option<usize> {
    firsts(items).filter_map(|(_, it)| if let Placed::Cell { table, .. } = it { Some(table.0.len()) } else { None }).min()
}

/// `items` above and below a page's foot: the lines and objects that do not stay above `cut` are in the second
/// part, moved up by `shift`, and what has a height of its own ends at `end` and goes on there.
pub(crate) fn divide(items: &[Placed], cut: Cut, end: f32, shift: f32) -> (Vec<Placed>, Vec<Placed>) {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let moved = |it: &Placed| {
        let mut it = it.clone();
        it.translate(0.0, -shift);
        it
    };
    for piece in pieces(items) {
        let Some(it) = piece.first() else { continue };
        if let Some((top, bottom)) = extent(it) {
            if cut.keeps(top, bottom) {
                a.extend_from_slice(piece);
            } else {
                b.extend(piece.iter().map(moved));
            }
            continue;
        }
        match it {
            Placed::Lines { para, l0, l1, y, .. } => {
                let lines = para.lines.get(*l0..*l1).unwrap_or(&[]);
                let from = y - lines.first().map_or(0.0, |line| line.top);
                let here = lines.iter().take_while(|line| cut.keeps(from + line.top, from + line.top + line.height)).count();
                let split = l0 + here;
                let part = |from: usize, to: usize, top: f32| {
                    let mut it = it.clone();
                    if let Placed::Lines { l0, l1, y, .. } = &mut it {
                        (*l0, *l1, *y) = (from, to, top);
                    }
                    it
                };
                if here > 0 {
                    a.push(part(*l0, split, *y));
                }
                if let Some(next) = lines.get(here) {
                    b.push(part(split, *l1, from + next.top - shift));
                }
            }
            // Shading and cell areas: the part above the cut stays, the rest moves up with the
            // continuation (a nested table's cell below the cut moves whole).
            Placed::Fill { rect, color } => {
                let (above, below) = split_rect(*rect, end, shift);
                a.extend(above.map(|rect| Placed::Fill { rect, color: *color }));
                b.extend(below.map(|rect| Placed::Fill { rect, color: *color }));
            }
            Placed::Cell { rect, table, row: r, cell, story } => {
                let (above, below) = split_rect(*rect, end, shift);
                let cell_at = |rect| Placed::Cell { rect, table: table.clone(), row: *r, cell: *cell, story: *story };
                a.extend(above.map(cell_at));
                b.extend(below.map(cell_at));
            }
            Placed::Rule { x0, y0, x1, y1, border } => {
                if (y0 - y1).abs() < 0.01 {
                    if *y0 <= end {
                        a.push(it.clone());
                    } else {
                        b.push(moved(it));
                    }
                } else {
                    let (t, bt) = (y0.min(*y1), y0.max(*y1));
                    if t < end {
                        a.push(Placed::Rule { x0: *x0, y0: t, x1: *x1, y1: bt.min(end), border: border.clone() });
                    }
                    if bt > end {
                        b.push(Placed::Rule { x0: *x0, y0: (t - shift).max(0.0), x1: *x1, y1: bt - shift, border: border.clone() });
                    }
                }
            }
            _ => {}
        }
    }
    (a, b)
}

/// The parts of `r` above `cut` and below it, the latter moved up by `shift` (onto the
/// continuation of a row split at `cut`).
fn split_rect(r: Rect, cut: f32, shift: f32) -> (Option<Rect>, Option<Rect>) {
    let above = (r.y < cut).then(|| Rect::new(r.x, r.y, r.w, (r.bottom().min(cut) - r.y).max(0.0)));
    let top = (r.y - shift).max(0.0);
    let below = (r.bottom() > cut).then(|| Rect::new(r.x, top, r.w, (r.bottom() - shift - top).max(0.0)));
    (above, below)
}

/// A cell's region for table-style conditional formatting: (header row, total row, first column,
/// last column, banded row, banded column).
type Region = (bool, bool, bool, bool, bool, bool);

/// The region of the cell at grid column `g` spanning `span` of `ncols` columns in row `ri`.
fn region_of(t: &Table, style: Option<&TableStyleProps>, ri: usize, g: usize, span: usize, ncols: usize) -> Region {
    let (look, nrows) = (&t.props.look, t.rows.len());
    let first_col = look.first_column && g == 0;
    let last_col = look.last_column && g.saturating_add(span) >= ncols && ncols > 1;
    let col_band = look.banded_columns && !first_col && g.saturating_sub(usize::from(look.first_column)).is_multiple_of(2);
    (look.header_row && ri == 0, look.total_row && ri + 1 == nrows && nrows > 1, first_col, last_col, banded(t, style, ri), col_band)
}

/// Whether row `ri` is in an odd band of the table style's banded rows (bands of the style's
/// band size, counted below the header row).
fn banded(t: &Table, style: Option<&TableStyleProps>, ri: usize) -> bool {
    let look = &t.props.look;
    let size = style.and_then(|s| s.parts.band_size).unwrap_or(1).clamp(1, 1000) as usize;
    look.banded_rows && !(look.header_row && ri == 0) && (ri.saturating_sub(usize::from(look.header_row)) / size).is_multiple_of(2)
}

/// The table style's text formatting in `region`: the whole table's, then the column band's, the
/// row band's, the first/last column's and the header/total row's (later regions win,
/// ECMA-376 §17.7.6).
fn region_text(st: &TableStyleProps, (header, total, first_col, last_col, band, col_band): Region) -> CellText {
    let mut chr = st.chr.clone();
    if col_band {
        chr.overlay(&st.parts.col_band_chr);
    }
    if band {
        chr.overlay(&st.parts.band_chr);
    }
    if first_col {
        chr.overlay(&st.parts.first_col_chr);
    }
    if last_col {
        chr.overlay(&st.parts.last_col_chr);
    }
    if header {
        chr.overlay(&st.parts.header_chr);
    } else if total {
        chr.overlay(&st.parts.total_chr);
    }
    CellText { para: st.para.clone(), chr }
}

/// Calls `visit` with each cell of `t` whose content shows, and the table style's text formatting there.
pub(crate) fn each_cell(doc: &kition_doc_doc::Document, t: &Table, visit: &mut dyn FnMut(&kition_doc_doc::table::Cell, Option<&CellText>)) {
    let style = t.props.style.as_deref().and_then(|id| doc.styles.table_style(id));
    let ncols = t.cols().clamp(1, kition_doc_doc::table::MAX_COLS);
    let mut last: Option<(Region, CellText)> = None;
    for (ri, row) in t.rows.iter().enumerate() {
        let mut g = row.props.columns_before;
        for cell in &row.cells {
            if let Some(style) = &style {
                let region = region_of(t, Some(style), ri, g, cell.span(), ncols);
                if last.as_ref().is_none_or(|(known, _)| *known != region) {
                    last = Some((region, region_text(style, region)));
                }
            }
            if cell.props.vmerge != VMerge::Continue {
                visit(cell, last.as_ref().map(|(_, text)| text));
            }
            g += cell.span();
        }
    }
}

/// Each column's narrowest and widest content, cell margins included: its longest word and its
/// longest line. A cell spanning columns shares what they lack between them; nested tables count
/// with their own. `None` when every cell is empty.
fn column_content(ctx: &mut Ctx, t: &Table, style: Option<&TableStyleProps>, depth: usize) -> Option<Vec<(f32, f32)>> {
    let margins_def = default_margins(t, style);
    let inside = table_borders(t, style).inside_v;
    let mut cols = vec![(0.0f32, 0.0f32); t.cols().max(1)];
    let mut spanning = Vec::new();
    let mut any = false;
    for (ri, row) in t.rows.iter().enumerate() {
        let mut g = row.props.columns_before;
        for cell in &row.cells {
            let span = cell.span();
            if cell.props.vmerge != VMerge::Continue {
                let text = style.map(|st| region_text(st, region_of(t, style, ri, g, cell.span(), cols.len())));
                let (lo, hi) = blocks_content(ctx, &cell.blocks, text.as_ref(), depth);
                any |= hi > 0.0;
                let m = cell.props.insets.unwrap_or(margins_def);
                let spaced = spaced_sides(t, cell, (g == 0, g + span >= cols.len()), inside.as_ref());
                let side = m[1] + m[3] + spaced.0 + spaced.1;
                let need = (lo + side, hi + side);
                match cols.get_mut(g) {
                    Some(col) if span == 1 => *col = (col.0.max(need.0), col.1.max(need.1)),
                    _ => spanning.push((g, span, need)),
                }
            }
            g += span;
        }
    }
    // What a cell needs more than its columns have goes to them in proportion to the widths they ask
    // for, or in equal parts.
    let wanted = if spanning.is_empty() { Vec::new() } else { wanted_widths(t, 0.0).0 };
    for (g, span, need) in spanning {
        let columns = g..(g + span).min(t.cols());
        let (Some(cs), Some(wanted)) = (cols.get_mut(columns.clone()), wanted.get(columns)) else { continue };
        let asked: f32 = wanted.iter().filter_map(|w| w.width).sum();
        let equal = 1.0 / cs.len().max(1) as f32;
        let (have_lo, have_hi) = cs.iter().fold((0.0, 0.0), |(l, h), c| (l + c.0, h + c.1));
        for (c, wanted) in cs.iter_mut().zip(wanted) {
            let share = if asked > 0.0 { wanted.width.unwrap_or(0.0) / asked } else { equal };
            c.0 += (need.0 - have_lo).max(0.0) * share;
            c.1 += (need.1 - have_hi).max(0.0) * share;
        }
    }
    any.then_some(cols)
}

/// The narrowest and widest a block list can be laid out.
fn blocks_content(ctx: &mut Ctx, blocks: &Blocks, text: Option<&CellText>, depth: usize) -> (f32, f32) {
    let (mut lo, mut hi) = (0.0f32, 0.0f32);
    for b in blocks.iter() {
        let (l, h) = match &**b {
            Block::Para(p) => {
                let label = list_level(ctx, p).map(|l| (String::new(), l));
                let pl = ctx.para_labelled(p, UNBOUNDED, text, &[], label);
                let gaps = crate::auto_spacing::before(&pl.clusters, &pl.styles, &p.text, &pl.rp, crate::auto_spacing::Gap::of(ctx.doc));
                para_content(&pl, &gaps)
            }
            // A nested table: its fixed width, else its columns' but at least its preferred width
            // (its own, else its grid's).
            Block::Table(nt) if depth < 8 => {
                let grid = nt.grid.iter().filter(|w| w.is_finite()).map(|w| w.max(0.0)).sum();
                let width = nt.props.width.filter(|w| w.is_finite()).unwrap_or(grid).clamp(0.0, UNBOUNDED);
                if nt.props.fixed && width > 0.0 {
                    (width, width)
                } else {
                    let style = table_style(ctx, nt);
                    let cols = column_content(ctx, nt, style.as_ref(), depth + 1).unwrap_or_default();
                    let (l, h) = cols.iter().fold((0.0, 0.0), |(l, h), c| (l + c.0, h + c.1));
                    (width.max(l), width.max(h))
                }
            }
            Block::Table(_) => (0.0, 0.0),
        };
        lo = lo.max(l);
        hi = hi.max(h);
    }
    (lo, hi)
}

/// The list level `p` is in, for its indents (without counting it: measuring isn't laying out).
fn list_level(ctx: &Ctx, p: &Paragraph) -> Option<kition_doc_doc::numbering::Level> {
    let n = p.props.numbering.or_else(|| ctx.doc.styles.resolve_para(&p.props).numbering).filter(|n| n.num != 0)?;
    ctx.doc.numbering.level(n.num, n.level).cloned()
}

/// A width to lay a paragraph out in so that only its own line breaks end lines.
const UNBOUNDED: f32 = 100_000.0;

/// A paragraph's longest word and longest line (between line breaks), indents included. `gaps`: the space
/// between its Chinese and its Latin text before each cluster, which ends with the line.
fn para_content(pl: &ParaLayout, gaps: &[f32]) -> (f32, f32) {
    let indents = pl.rp.indent_left.max(0.0) + pl.rp.indent_right.max(0.0) + pl.rp.indent_first.max(0.0);
    // `held`: the spaces that hold what comes after them to the word before.
    let (mut word, mut line, mut spaces, mut held) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let (mut lo, mut hi) = (0.0f32, 0.0f32);
    for (k, c) in pl.clusters.iter().enumerate() {
        let adv = if c.adv.is_finite() { c.adv.clamp(0.0, UNBOUNDED) } else { 0.0 };
        let gap = gaps.get(k).copied().unwrap_or(0.0);
        match c.kind {
            ClKind::Space => {
                held += adv;
                spaces += adv;
                if c.break_after {
                    lo = lo.max(word);
                    (word, held) = (0.0, 0.0);
                }
            }
            ClKind::LineBreak | ClKind::PageBreak | ClKind::ColumnBreak => {
                lo = lo.max(word);
                hi = hi.max(line);
                (word, line, spaces, held) = (0.0, 0.0, 0.0, 0.0);
            }
            _ => {
                word += adv + if word > 0.0 { held + gap } else { 0.0 };
                line += spaces + adv + if line > 0.0 { gap } else { 0.0 };
                (spaces, held) = (0.0, 0.0);
                if c.break_after {
                    lo = lo.max(word);
                    word = 0.0;
                }
            }
        }
    }
    (lo.max(word) + indents, hi.max(line) + indents)
}

/// Narrow a grid wider than `room` to it, every column in proportion to what it has between its cells'
/// margins (`outside`, left and right together).
fn narrow(grid: &mut [f32], room: f32, outside: f32) {
    let sum = grid.iter().sum::<f32>();
    if !room.is_finite() || room <= 0.0 || sum <= room + 0.01 {
        return;
    }
    let inside: f32 = grid.iter().map(|w| (w - outside).max(0.0)).sum();
    if inside > sum - room && grid.iter().all(|w| *w >= outside) {
        let k = 1.0 - (sum - room) / inside;
        grid.iter_mut().for_each(|w| *w = outside + (*w - outside) * k);
    } else {
        grid.iter_mut().for_each(|w| *w *= room / sum);
    }
}

/// Whether nothing in `t` asks for a width (its own or any cell's): its columns then follow
/// their content alone.
fn is_automatic(t: &Table) -> bool {
    t.props.width.is_none()
        && t.props.width_pct.is_none()
        && t.rows.iter().all(|r| r.cells.iter().all(|c| c.props.width.is_none() && c.props.width_pct.is_none()))
}

/// The columns of a table with no preferred width anywhere (the table's and every cell's
/// automatic): they come from their content alone, each its widest line if they all fit in
/// `avail`, else shared out between narrowest and widest in proportion to how much each can give.
fn share_room(grid: &mut [f32], content: &[(f32, f32)], avail: f32) {
    if grid.len() != content.len() || !avail.is_finite() {
        return;
    }
    let (lo, hi) = content.iter().fold((0.0f32, 0.0f32), |(l, h), c| (l + c.0, h + c.1.max(c.0)));
    let k = if hi <= avail {
        1.0
    } else if lo >= avail || hi - lo < 0.01 {
        0.0
    } else {
        (avail - lo) / (hi - lo)
    };
    for (w, c) in grid.iter_mut().zip(content) {
        *w = (c.0 + (c.1.max(c.0) - c.0) * k).max(4.0);
    }
}

/// What the cells of a grid column ask for.
#[derive(Clone, Copy, Debug, Default)]
struct Wanted {
    /// The widest width a cell of it sets; `None`: every cell leaves it to the content.
    width: Option<f32>,
    /// The widest width of its cells whose text keeps to one line: it gets no narrower.
    firm: f32,
    /// A cell whose text keeps to one line leaves its width to it: the column gets no narrower than its
    /// widest line.
    whole: bool,
}

/// Columns next to one another, under a cell that sets a width and whose text keeps to one line: how
/// wide they are together at least.
struct Firm {
    columns: std::ops::Range<usize>,
    width: f32,
}

/// What the cells of `t` ask for, by grid column; a percentage is of `base`. The cells in one column
/// say it themselves; one spanning several, those that end first before the others, gives what its columns
/// lack to the last of them nothing is said of, or to its last one.
fn wanted_widths(t: &Table, base: f32) -> (Vec<Wanted>, Vec<Firm>) {
    let mut wanted = vec![Wanted::default(); t.cols().max(1)];
    let mut firm = Vec::new();
    let mut spanning = Vec::new();
    for row in &t.rows {
        let mut g = row.props.columns_before;
        for cell in &row.cells {
            let span = cell.span();
            if cell.props.no_wrap
                && span == 1
                && cell.props.width.is_none()
                && let Some(column) = wanted.get_mut(g)
            {
                column.whole = true;
            }
            let width = cell.props.width.or(cell.props.width_pct.map(|p| base * p / 100.0)).filter(|w| w.is_finite() && *w > 0.0);
            if let Some(width) = width {
                match wanted.get_mut(g) {
                    Some(column) if span == 1 => {
                        column.width = Some(column.width.map_or(width, |w| w.max(width)));
                        if cell.props.no_wrap {
                            column.firm = column.firm.max(width);
                        }
                    }
                    _ => {
                        spanning.push((g, span, width));
                        if cell.props.no_wrap {
                            firm.push(Firm { columns: g..g + span, width });
                        }
                    }
                }
            }
            g += span;
        }
    }
    // From the left on: a cell that ends before another one says how wide the columns it shares with it are.
    spanning.sort_by_key(|(g, span, _)| (g + span, *span));
    let count = wanted.len();
    for (g, span, width) in spanning {
        let Some(columns) = wanted.get_mut(g..(g + span).min(count)) else { continue };
        let lacking = width - columns.iter().filter_map(|c| c.width).sum::<f32>();
        let at = columns.iter().rposition(|c| c.width.is_none()).or(columns.len().checked_sub(1));
        if lacking > 0.0
            && let Some(column) = at.and_then(|at| columns.get_mut(at))
        {
            column.width = Some(column.width.unwrap_or(0.0) + lacking);
        }
    }
    (wanted, firm)
}

/// Widens `least`, how narrow the columns `grid` may get, where a cell over several of them keeps
/// them wider together: each of them by a share as wide as it is, up to the width it has.
fn hold(least: &mut [f32], grid: &[f32], firm: &Firm) {
    let (Some(least), Some(grid)) = (least.get_mut(firm.columns.clone()), grid.get(firm.columns.clone())) else { return };
    // Each round fills a column or ends.
    for _ in 0..grid.len() {
        let lacking = firm.width - least.iter().sum::<f32>();
        let open: f32 = grid.iter().zip(&*least).filter(|(w, least)| *w > *least).map(|(w, least)| w + least).sum();
        if lacking <= 0.01 || open <= 0.0 {
            return;
        }
        for (w, least) in grid.iter().zip(least.iter_mut()).filter(|(w, least)| **w > **least) {
            *least = (*least + lacking * (w + *least) / open).min(*w);
        }
    }
}

/// The columns of a table that is not fixed and whose own width or a cell's is set (in points, or of
/// `room`, the room it has from its indent, its cells' margins taking `outside` of each column): each
/// as wide as its cells ask for, or as its longest word if that is wider, or as its widest line if they
/// ask for nothing. Then the table takes the width it asks for (`target`), or without one fits in its
/// room:
/// - columns nothing is asked for take what is left, or without any the columns widen in proportion;
/// - a table too wide takes the excess from what the columns have to spare over their longest words and
///   the cells that keep to one line, those nothing is asked for first. When that is not enough it stays
///   wider than it asks for: as wide as its room, or as its columns need if it asks for more than that.
fn fit_columns(grid: &mut [f32], content: &[(f32, f32)], t: &Table, (room, outside): (f32, f32), target: Option<f32>) {
    let room = room.max(4.0);
    let (wanted, firm) = wanted_widths(t, target.unwrap_or(room));
    if grid.len() != content.len() || grid.len() != wanted.len() || !room.is_finite() {
        return;
    }
    let stored = grid.to_vec();
    let least = |(c, w): (&(f32, f32), &Wanted)| c.0.max(w.firm).max(if w.whole { c.1 } else { 4.0 });
    let mut least: Vec<f32> = content.iter().zip(&wanted).map(least).collect();
    for (((w, c), wanted), least) in grid.iter_mut().zip(content).zip(&wanted).zip(&least) {
        *w = wanted.width.unwrap_or(c.1).max(*least);
    }
    firm.iter().for_each(|firm| hold(&mut least, grid, firm));
    let sum: f32 = grid.iter().sum();
    let goal = target.unwrap_or(sum.min(room));
    if sum < goal {
        let open: f32 = grid.iter().zip(&wanted).filter(|(_, wanted)| wanted.width.is_none()).map(|(w, _)| *w).sum();
        for (w, wanted) in grid.iter_mut().zip(&wanted) {
            if open <= 0.0 {
                *w *= goal / sum;
            } else if wanted.width.is_none() {
                *w += (goal - sum) * *w / open;
            }
        }
    } else if sum > goal {
        for open in [true, false] {
            let excess = grid.iter().sum::<f32>() - goal;
            let giving = |wanted: &Wanted| wanted.width.is_none() == open;
            let spare: f32 = grid.iter().zip(&least).zip(&wanted).filter(|(_, wanted)| giving(wanted)).map(|((w, least), _)| w - least).sum();
            if excess > 0.0 && spare > 0.0 {
                let share = (excess / spare).min(1.0);
                for ((w, least), _) in grid.iter_mut().zip(&least).zip(&wanted).filter(|(_, wanted)| giving(wanted)) {
                    *w -= (*w - least) * share;
                }
            }
        }
        if goal <= room && grid.iter().sum::<f32>() > room + 0.01 {
            // With cells over several columns, columns stored otherwise than the cells ask for, and as wide
            // together as they may be, were worked out from this text before.
            let spanned = t.rows.iter().any(|row| row.cells.iter().any(|cell| cell.span() > 1));
            let fitted = stored.iter().zip(&wanted).any(|(w, wanted)| wanted.width.is_some_and(|x| (x - w).abs() > 1.0));
            if spanned && fitted && (stored.iter().sum::<f32>() - goal).abs() <= 1.0 {
                grid.copy_from_slice(&stored);
            } else {
                narrow(grid, room, outside);
            }
        }
    }
}
