//! Keep-with-next measurements use isolated walk state and the real table row splitter.

use std::collections::HashMap;

use kition_doc_doc::{Document, Row, Table, numbering::Counters, resolve::ResolvedPara};

use crate::{Block, Ctx, LayoutCache, LayoutOptions, LineEnd, Placed, StoryRef, ViewMode, border_room, paragraph_spacing, spacing_units, table};

#[derive(PartialEq, Eq)]
struct TableKey {
    width: u32,
    grid: Option<u32>,
    page: (u32, u32, u32, u32),
    equation: u32,
    counters: Counters,
}

pub(super) struct TableStart {
    key: TableKey,
    first: Kept,
    total: f32,
}

/// The height rows kept together need on one page.
#[derive(Clone, Copy)]
pub(super) struct Kept {
    pub height: f32,
    /// The table's last row is one of them: it is kept with what follows the table.
    pub open: bool,
}

impl TableStart {
    fn reserved(&self, floating: bool, capacity: f32) -> Kept {
        if floating && self.total <= capacity + 0.01 { Kept { height: 0.0, open: false } } else { self.first }
    }
}

/// Whether a row stays on the page of the next one: the first paragraph of its first cell is kept
/// with the next.
pub(super) fn keeps_next(doc: &Document, row: &Row) -> bool {
    let first = row.cells.first().and_then(|cell| cell.blocks.first());
    matches!(first.map(AsRef::as_ref), Some(Block::Para(paragraph)) if doc.styles.resolve_para(&paragraph.props).keep_next)
}

/// The height set for a row, which its part on the page it starts on has at least; 0 for none.
pub(super) fn set_height(row: &Row) -> f32 {
    row.props.height.filter(|height| height.is_finite()).map_or(0.0, |height| height.max(0.0))
}

/// What the rows from `from` on that are kept together need: each whole, and the first piece of the
/// row they are kept with.
pub(super) fn kept_rows(doc: &Document, table: &Table, layout: &table::TableLayout, from: usize, floating: bool) -> Kept {
    let mut height = 0.0;
    for (row, placed) in table.rows.iter().zip(&layout.rows).skip(from) {
        if floating || !keeps_next(doc, row) {
            let piece = first_piece(placed, row.props.cant_split || row.props.header).max(set_height(row)).min(placed.height);
            return Kept { height: height + piece, open: false };
        }
        height += placed.height;
    }
    Kept { height, open: height > 0.0 }
}

fn first_piece(row: &table::RowLayout, whole: bool) -> f32 {
    if whole {
        return row.height;
    }
    let row = &*row.topped();
    let mut cuts = Vec::new();
    for item in &row.items {
        if let Some(rect) = item.turned_bounds() {
            cuts.push(rect.bottom());
            continue;
        }
        match item {
            Placed::Lines { para, l0, l1, y, .. } => {
                let base = para.lines.get(*l0).map_or(0.0, |line| line.top);
                for line in para.lines.get(*l0..*l1).unwrap_or(&[]) {
                    cuts.push(y + line.top - base + line.height);
                }
            }
            Placed::Image { rect, .. } | Placed::Shape { rect, .. } | Placed::Graphic { rect, .. } => cuts.push(rect.bottom()),
            _ => {}
        }
    }
    // (Below its text a part of a row has the margins and borders a row ends with.)
    cuts.iter_mut().for_each(|cut| *cut += row.edges.1);
    cuts.retain(|cut| cut.is_finite() && *cut > 0.0 && *cut < row.height);
    cuts.sort_by(f32::total_cmp);
    cuts.dedup();
    // Blank extra row height cannot necessarily split even if its text fits. Use the
    // placement splitter's decision rather than assuming that the first text line suffices.
    cuts.into_iter().find(|cut| table::split_row(row, *cut).is_some()).unwrap_or(row.height)
}

fn table_height(ctx: &mut Ctx, peek: &mut Ctx, table: &Table, block: usize, width: f32, capacity: f32) -> Kept {
    let key = TableKey {
        width: width.to_bits(),
        grid: peek.grid_pitch.map(f32::to_bits),
        page: peek.fields.page_key(),
        equation: peek.eq_count,
        counters: peek.counters.clone(),
    };
    let floating = table.props.float.is_some() && ctx.opts.view == ViewMode::Print;
    if let Some(cached) = ctx.table_starts.get(&block).filter(|cached| cached.key == key) {
        return cached.reserved(floating, capacity);
    }
    let layout = table::layout_table(peek, StoryRef::Body, table, &[block as u32], width, 1);
    let measured = TableStart { key, first: kept_rows(ctx.doc, table, &layout, 0, floating), total: layout.rows.iter().map(|row| row.height).sum() };
    let reserved = measured.reserved(floating, capacity);
    ctx.table_starts.insert(block, measured);
    reserved
}

/// What a chain needs below `previous` (`None` after a table's last row) in the `available` rest of the
/// page to stay whole, up to the first explicit or section break, and the gap before it: more than
/// `available` when it breaks there. `capacity`: an empty column's height.
pub(super) fn height(
    ctx: &mut Ctx,
    block: usize,
    section_end: usize,
    width: f32,
    previous: Option<&ResolvedPara>,
    available: f32,
    capacity: f32,
) -> (f32, f32) {
    let options = options(ctx.opts);
    // The lookahead's own cache, taken out of the walk's for this measurement and put back after.
    let mut cache = ctx.cache.peek.take().map_or_else(LayoutCache::new, |cache| *cache);
    let measured = measure(ctx, &mut cache, &options, block, section_end, width, previous, available, capacity);
    ctx.cache.peek = Some(Box::new(cache));
    measured
}

/// What the lookahead lays paragraphs out with: the walk's options without proofing marks.
pub(super) fn options(opts: &LayoutOptions) -> LayoutOptions {
    LayoutOptions { proofing: false, ..opts.clone() }
}

#[allow(clippy::too_many_arguments)]
fn measure(
    ctx: &mut Ctx,
    cache: &mut LayoutCache,
    options: &LayoutOptions,
    block: usize,
    section_end: usize,
    width: f32,
    previous: Option<&ResolvedPara>,
    available: f32,
    capacity: f32,
) -> (f32, f32) {
    let doc = ctx.doc;
    let mut peek = Ctx {
        doc,
        cache,
        opts: options,
        counters: ctx.counters.clone(),
        fields: ctx.fields.clone(),
        notes_hash: ctx.notes_hash,
        numbers: HashMap::new(),
        eq_count: ctx.eq_count,
        grid_pitch: ctx.grid_pitch,
        char_grid: ctx.char_grid,
        cells: ctx.cells.clone(),
        vertical: ctx.vertical,
        margins: ctx.margins,
        gone: false,
        upright: ctx.upright,
        kern_marks: ctx.kern_marks,
        held: ctx.held,
        boxes: Default::default(),
        table_starts: HashMap::new(),
    };
    let mut previous = previous.cloned();
    let following = doc.body.get(block.saturating_add(1)).map(AsRef::as_ref);
    if let Some(previous) = &mut previous {
        previous.space_after = spacing_units::margins(doc, previous, (None, following), None, false, false).1;
    }
    let mut height = 0.0;
    let mut first_gap = None;
    for index in block.saturating_add(1)..=section_end {
        let Some(next) = doc.body.get(index) else { break };
        match &**next {
            Block::Para(paragraph) => {
                let label = peek.next_label(paragraph);
                if peek.hides(paragraph, doc.body.get(index + 1).map(AsRef::as_ref), None) {
                    continue;
                }
                let layout = peek.para_labelled(paragraph, peek.line_width(paragraph, width), None, &[], label);
                if layout.rp.page_break_before {
                    break;
                }
                let neighbors =
                    (index.checked_sub(1).and_then(|index| doc.body.get(index)).map(AsRef::as_ref), doc.body.get(index + 1).map(AsRef::as_ref));
                let (before, after) = spacing_units::margins(doc, &layout.rp, neighbors, None, false, false);
                let room = border_room(doc, &layout.rp, neighbors, None);
                let above = previous.as_ref().map(|above| (above.style.as_str(), above.contextual_spacing, above.space_after));
                let gap = above.map_or(0.0, |(_, _, after)| after) + paragraph_spacing(&layout.rp, above, before) + room.top;
                let forced = layout.lines.iter().find(|line| matches!(line.end, LineEnd::PageBreak | LineEnd::ColumnBreak));
                let continues = layout.rp.keep_next && forced.is_none() && index < section_end;
                let whole = forced.map_or(layout.height + room.bottom, |line| line.top + line.height);
                // A paragraph that breaks between its lines at the page's end is with the one before
                // and the one after it: only one that fits whole carries the chain on.
                let together = layout.rp.keep_lines || (continues && height + gap + whole <= available + 0.01);
                let reserved = if together {
                    whole
                } else {
                    // The lines the paragraph needs on this page for the one before to stay with
                    // it: its first line, or its first two under widow control, which moves a
                    // single first line on (the orphan rule), and three lines together.
                    let lines = match layout.lines.len() {
                        count @ (2 | 3) if layout.rp.widow_control => count,
                        count if layout.rp.widow_control => count.min(2),
                        _ => 1,
                    };
                    let lines = layout
                        .lines
                        .iter()
                        .position(|line| matches!(line.end, LineEnd::PageBreak | LineEnd::ColumnBreak))
                        .map_or(lines, |at| lines.min(at + 1));
                    lines.checked_sub(1).and_then(|last| layout.lines.get(last)).map_or(0.0, |line| line.top + line.height)
                };
                first_gap.get_or_insert(gap);
                height += gap + reserved;
                if !continues || !together || height > available {
                    break;
                }
                previous = Some(ResolvedPara { space_after: after, ..layout.rp.clone() });
            }
            Block::Table(table) => {
                let kept = table_height(ctx, &mut peek, table, index, width, capacity);
                if kept.height > 0.0 {
                    let gap = previous.take().map_or(0.0, |above| above.space_after);
                    first_gap.get_or_insert(gap);
                    height += gap + kept.height;
                }
                if !kept.open || height > available {
                    break;
                }
            }
        }
    }
    (height, first_gap.unwrap_or(0.0))
}
