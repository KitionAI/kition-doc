//! Tables: a column grid, rows and cells (cells hold block lists). Merges follow OOXML: a cell
//! spans `span` grid columns; vertical merges are `Restart` + `Continue` cells.

use serde::{Deserialize, Serialize};

use crate::props::{CellProps, RowProps, TableProps, VMerge, Wrapper, WrapperKind};
use crate::{Block, Blocks, Paragraph, para_block};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Cell {
    #[serde(default)]
    pub props: CellProps,
    pub blocks: Blocks,
}

impl Cell {
    pub fn empty() -> Cell {
        Cell { props: CellProps { span: 1, ..Default::default() }, blocks: vec![para_block(Paragraph::new())] }
    }
    pub fn with_text(s: &str) -> Cell {
        Cell { props: CellProps { span: 1, ..Default::default() }, blocks: vec![para_block(Paragraph::with_text(s, Default::default()))] }
    }
    pub fn span(&self) -> usize {
        self.props.span.clamp(1, 63) as usize
    }
    /// A cell without words that looks as this one: its formatting, its first paragraph's and its
    /// words'.
    fn emptied(&self) -> Cell {
        let first = self.blocks.iter().find_map(|b| b.as_para()).map_or_else(Paragraph::new, Paragraph::emptied);
        Cell { props: CellProps { fmt_change: None, ..self.props.clone() }, blocks: vec![para_block(first)] }
    }

    /// The cell's tracked insertion, deletion or merge ([`WrapperKind::Cell`]), kept with its first block.
    pub fn tracked(&self) -> Option<&Wrapper> {
        let wrap = match self.blocks.first().map(|b| &**b) {
            Some(Block::Para(p)) => &p.wrap,
            Some(Block::Table(t)) => &t.wrap,
            None => return None,
        };
        wrap.iter().find(|w| w.kind() == WrapperKind::Cell)
    }

    /// Accepts or rejects the cell's tracked insertion, deletion or merge: false when the cell goes
    /// (a deletion accepted, an insertion rejected), its content with it.
    fn settle(&mut self, accept: bool) -> bool {
        let Some(tracked) = self.tracked() else { return true };
        let merge = |name: &str| {
            let value = tracked.attr(name)?;
            Some(if value.starts_with("rest") { VMerge::Restart } else { VMerge::Continue })
        };
        match tracked.element() {
            "w:cellIns" if !accept => return false,
            "w:cellDel" if accept => return false,
            // Merged over rows as it now is, or as it was.
            "w:cellMerge" => {
                let to = if accept { merge("w:vMerge").unwrap_or(self.props.vmerge) } else { merge("w:vMergeOrig").unwrap_or(VMerge::None) };
                self.props.vmerge = to;
            }
            _ => {}
        }
        match self.blocks.first_mut().map(std::sync::Arc::make_mut) {
            Some(Block::Para(p)) => p.wrap.retain(|w| w.kind() != WrapperKind::Cell),
            Some(Block::Table(t)) => t.wrap.retain(|w| w.kind() != WrapperKind::Cell),
            None => {}
        }
        true
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Row {
    #[serde(default)]
    pub props: RowProps,
    pub cells: Vec<Cell>,
    /// The content controls and custom XML elements around the row, outermost first, kept to be
    /// written back (see [`crate::props::Wrapper`]): rows side by side that carry the same
    /// wrapper are in one element (a repeating section and its items).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrap: Vec<crate::props::Wrapper>,
}

impl Row {
    /// The row's tracked insertion or deletion ([`WrapperKind::Inserted`],
    /// [`WrapperKind::Deleted`]), the deletion first.
    pub fn tracked(&self) -> Option<&Wrapper> {
        let of = |kind| self.wrap.iter().find(move |w| w.kind() == kind);
        of(WrapperKind::Deleted).or_else(|| of(WrapperKind::Inserted))
    }

    /// Whether the row or one of its cells was inserted, deleted or merged, a tracked change.
    pub fn is_tracked(&self) -> bool {
        self.tracked().is_some() || self.cells.iter().any(|c| c.tracked().is_some())
    }

    /// Accepts or rejects the tracked insertion, deletion or merge of the row and its cells: false
    /// when the row goes.
    pub fn settle(&mut self, accept: bool) -> bool {
        let goes = if accept { WrapperKind::Deleted } else { WrapperKind::Inserted };
        if self.wrap.iter().any(|w| w.kind() == goes) {
            return false;
        }
        self.wrap.retain(|w| !matches!(w.kind(), WrapperKind::Inserted | WrapperKind::Deleted));
        for i in (0..self.cells.len()).rev() {
            self.settle_cell(i, accept);
        }
        !self.cells.is_empty()
    }

    /// Accepts or rejects the tracked insertion, deletion or merge of cell `i`: false when the cell
    /// goes. The row then ends that many columns earlier.
    pub fn settle_cell(&mut self, i: usize, accept: bool) -> bool {
        let Some(cell) = self.cells.get_mut(i) else { return true };
        let span = cell.span();
        if cell.settle(accept) {
            return true;
        }
        self.cells.remove(i);
        self.props.columns_after += span;
        false
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Table {
    /// The table's own id ([`crate::ids::table`]): it stays when rows are added, removed or
    /// moved. A file format has none: a table read from one takes its first row's on its first
    /// read ([`crate::Document::ensure_para_ids`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    #[serde(default)]
    pub props: TableProps,
    /// Grid column widths, points.
    pub grid: Vec<f32>,
    pub rows: Vec<Row>,
    /// The content controls and custom XML elements around the table, outermost first, kept to
    /// be written back (see [`crate::props::Wrapper`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrap: Vec<crate::props::Wrapper>,
}

/// The cell margins of a table that sets none, nor its style: top, left, bottom, right, points.
pub const CELL_MARGINS: [f32; 4] = [0.0, 5.4, 0.0, 5.4];

/// Hard limits that keep hostile input from exhausting memory.
pub const MAX_ROWS: usize = 32_767;
pub const MAX_COLS: usize = 63;

impl Table {
    /// A `rows × cols` table spanning `width` points, "Table Grid" style.
    pub fn new(rows: usize, cols: usize, width: f32) -> Table {
        let rows = rows.clamp(1, MAX_ROWS);
        let cols = cols.clamp(1, MAX_COLS);
        let w = (width / cols as f32).max(6.0);
        Table {
            id: None,
            props: TableProps { style: Some("TableGrid".into()), ..Default::default() },
            grid: vec![w; cols],
            rows: (0..rows)
                .map(|_| Row {
                    props: RowProps::default(),
                    cells: (0..cols)
                        .map(|_| {
                            let mut c = Cell::empty();
                            c.props.width = Some(w);
                            c
                        })
                        .collect(),
                    wrap: Vec::new(),
                })
                .collect(),
            wrap: Vec::new(),
        }
    }

    pub fn cols(&self) -> usize {
        self.grid.len().max(
            self.rows
                .iter()
                .map(|r| r.props.columns_before + r.cells.iter().map(Cell::span).sum::<usize>() + r.props.columns_after)
                .max()
                .unwrap_or(0),
        )
    }

    /// Grid column where cell `c` of row `r` starts.
    pub fn grid_col(&self, r: usize, c: usize) -> usize {
        self.rows.get(r).map(|row| row.props.columns_before + row.cells.iter().take(c).map(Cell::span).sum::<usize>()).unwrap_or(0)
    }

    /// Cell index in row `r` that covers grid column `g`.
    pub fn cell_at_grid(&self, r: usize, g: usize) -> Option<usize> {
        let row = self.rows.get(r)?;
        let mut x = row.props.columns_before;
        if g < x {
            return None;
        }
        for (i, c) in row.cells.iter().enumerate() {
            if g < x + c.span() {
                return Some(i);
            }
            x += c.span();
        }
        None
    }

    /// Whether cell `c` of a new row at `at`, copied from row `like`, is part of a cell merged down
    /// through both: it goes on in the row copied, or starts there and goes on below the new one.
    pub fn joins_merge(&self, at: usize, like: usize, c: usize) -> bool {
        let vmerge = |r: usize, c: usize| self.rows.get(r).and_then(|row| row.cells.get(c)).map(|cell| cell.props.vmerge);
        match vmerge(like, c) {
            Some(VMerge::Continue) => true,
            Some(VMerge::Restart) if at > like => {
                self.cell_at_grid(at, self.grid_col(like, c)).and_then(|below| vmerge(at, below)) == Some(VMerge::Continue)
            }
            _ => false,
        }
    }

    /// Insert a row copied (formatting, empty text) from row `like` at index `at`.
    pub fn insert_row(&mut self, at: usize, like: usize) {
        let Some(src) = self.rows.get(like.min(self.rows.len().saturating_sub(1))) else { return };
        if self.rows.len() >= MAX_ROWS {
            return;
        }
        // In the elements around it (a repeating section), not inserted or deleted as it was.
        let wrap = src.wrap.iter().filter(|w| w.kind() == WrapperKind::Element).cloned().collect();
        let mut row = Row { props: src.props.clone(), cells: Vec::with_capacity(src.cells.len()), wrap };
        row.props.header = false;
        // The new row is another row: it gets an id of its own (`Document::ensure_para_ids`), and
        // the row it copies keeps its id and its cells', above or below it.
        row.props.para_id = None;
        row.props.fmt_change = None;
        for (c, cell) in src.cells.iter().enumerate() {
            let mut new = cell.emptied();
            new.props.vmerge = if self.joins_merge(at, like, c) { VMerge::Continue } else { VMerge::None };
            row.cells.push(new);
        }
        self.rows.insert(at.min(self.rows.len()), row);
    }

    pub fn delete_row(&mut self, r: usize) {
        if r < self.rows.len() {
            self.rows.remove(r);
        }
    }

    /// Insert a grid column at grid index `g` that looks as the one before it.
    pub fn insert_col(&mut self, g: usize) {
        self.insert_col_like(g, g.saturating_sub(1));
    }

    /// Insert a grid column at grid index `g` that looks as column `like` (cells spanning `g` widen
    /// instead).
    pub fn insert_col_like(&mut self, g: usize, like: usize) {
        if self.grid.len() >= MAX_COLS {
            return;
        }
        let g = g.min(self.grid.len());
        let w = self.grid.get(g.min(self.grid.len().saturating_sub(1))).copied().unwrap_or(72.0);
        self.grid.insert(g, w);
        for r in 0..self.rows.len() {
            let look = self.cell_at_grid(r, like).and_then(|i| self.rows.get(r)?.cells.get(i)).map_or_else(Cell::empty, Cell::emptied);
            let new = Cell { props: CellProps { span: 1, vmerge: VMerge::None, width: Some(w), width_pct: None, ..look.props }, blocks: look.blocks };
            let mut idx = None;
            if let Some(row) = self.rows.get_mut(r) {
                // Before the row's first cell, or past its last: the row starts or ends a column
                // further in, as it did.
                let mut x = row.props.columns_before;
                let end = x + row.cells.iter().map(Cell::span).sum::<usize>();
                if g < x {
                    row.props.columns_before += 1;
                    continue;
                }
                if g > end && row.props.columns_after > 0 {
                    row.props.columns_after += 1;
                    continue;
                }
                for (i, c) in row.cells.iter().enumerate() {
                    if g <= x {
                        idx = Some((i, false));
                        break;
                    }
                    if g < x + c.span() {
                        idx = Some((i, true));
                        break;
                    }
                    x += c.span();
                }
            }
            if let Some(row) = self.rows.get_mut(r) {
                match idx {
                    Some((i, true)) => {
                        if let Some(c) = row.cells.get_mut(i) {
                            c.props.span += 1;
                        }
                    }
                    Some((i, false)) => row.cells.insert(i, new),
                    None => row.cells.push(new),
                }
            }
        }
    }

    /// Delete grid column `g` (spanning cells shrink).
    pub fn delete_col(&mut self, g: usize) {
        if g >= self.grid.len() || self.grid.len() <= 1 {
            return;
        }
        self.grid.remove(g);
        for row in &mut self.rows {
            // The columns the row leaves out before its first cell and after its last hold no cell.
            let mut x = row.props.columns_before;
            if g < x {
                row.props.columns_before -= 1;
                continue;
            }
            let mut rm = None;
            let mut covered = false;
            for (i, c) in row.cells.iter_mut().enumerate() {
                if g < x + c.span() {
                    covered = true;
                    if c.span() > 1 {
                        c.props.span -= 1;
                    } else {
                        rm = Some(i);
                    }
                    break;
                }
                x += c.span();
            }
            if let Some(i) = rm {
                row.cells.remove(i);
            } else if !covered {
                row.props.columns_after = row.props.columns_after.saturating_sub(1);
            }
        }
        self.rows.retain(|r| !r.cells.is_empty());
    }

    /// Merge cells `c0..=c1` of row `r` horizontally (content is concatenated).
    pub fn merge_right(&mut self, r: usize, c0: usize, c1: usize) {
        let Some(row) = self.rows.get_mut(r) else { return };
        if c1 <= c0 || c1 >= row.cells.len() {
            return;
        }
        let removed: Vec<Cell> = row.cells.drain(c0 + 1..=c1).collect();
        if let Some(first) = row.cells.get_mut(c0) {
            for c in removed {
                first.props.span += c.props.span.max(1);
                let nonempty: Vec<_> = c.blocks.into_iter().filter(|b| b.as_para().is_none_or(|p| !p.is_empty())).collect();
                first.blocks.extend(nonempty);
            }
            if first.blocks.len() > 1 && first.blocks.first().and_then(|b| b.as_para()).is_some_and(Paragraph::is_empty) {
                first.blocks.remove(0);
            }
        }
    }

    /// Merge a rectangle of cells (rows r0..=r1, grid columns g0..=g1).
    pub fn merge(&mut self, r0: usize, r1: usize, g0: usize, g1: usize) {
        for r in r0..=r1.min(self.rows.len().saturating_sub(1)) {
            let (Some(a), Some(b)) = (self.cell_at_grid(r, g0), self.cell_at_grid(r, g1)) else { continue };
            self.merge_right(r, a, b);
            if let Some(c) = self.rows.get_mut(r).and_then(|row| row.cells.get_mut(a)) {
                c.props.vmerge = if r1 == r0 {
                    VMerge::None
                } else if r == r0 {
                    VMerge::Restart
                } else {
                    VMerge::Continue
                };
            }
        }
        // Move content of continued cells into the restart cell.
        if r1 > r0
            && let Some(a) = self.cell_at_grid(r0, g0)
        {
            let mut moved = Vec::new();
            for r in r0 + 1..=r1.min(self.rows.len().saturating_sub(1)) {
                if let Some(c) = self.cell_at_grid(r, g0).and_then(|ci| self.rows.get_mut(r).and_then(|row| row.cells.get_mut(ci))) {
                    let blocks = std::mem::replace(&mut c.blocks, vec![para_block(Paragraph::new())]);
                    moved.extend(blocks.into_iter().filter(|b| b.as_para().is_none_or(|p| !p.is_empty())));
                }
            }
            if let Some(c) = self.rows.get_mut(r0).and_then(|row| row.cells.get_mut(a)) {
                c.blocks.extend(moved);
            }
        }
    }

    /// Split cell `c` of row `r` into `n` cells horizontally.
    pub fn split_cell(&mut self, r: usize, c: usize, n: usize) {
        let n = n.clamp(1, MAX_COLS);
        let Some(row) = self.rows.get_mut(r) else { return };
        let Some(cell) = row.cells.get_mut(c) else { return };
        let span = cell.span();
        if n <= 1 {
            return;
        }
        let w = cell.props.width.map(|w| w / n as f32);
        cell.props.width = w;
        if span >= n {
            cell.props.span = (span - (n - 1)) as u32;
            for k in 1..n {
                let mut nc = Cell::empty();
                nc.props.width = w;
                row.cells.insert(c + k, nc);
            }
        } else {
            // Need more grid columns: widen the grid at this column for every other row.
            let g = self.grid_col(r, c);
            let extra = n - span;
            for _ in 0..extra {
                self.insert_col(g + span);
            }
            // After insert_col this row got empty cells inserted (or the cell widened): normalise
            // the target row to n cells spanning one column each.
            if let Some(row) = self.rows.get_mut(r) {
                let left_out = row.props.columns_before + row.props.columns_after;
                let mut x = row.props.columns_before;
                for cell in row.cells.iter_mut() {
                    if x == g {
                        cell.props.span = 1;
                    }
                    x += cell.span();
                }
                let have = left_out + row.cells.iter().map(Cell::span).sum::<usize>();
                let want = self.grid.len();
                for _ in have..want {
                    row.cells.insert((c + 1).min(row.cells.len()), Cell::empty());
                }
            }
        }
    }

    pub fn total_width(&self) -> f32 {
        self.grid.iter().sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_table_shape() {
        let t = Table::new(3, 4, 468.0);
        assert_eq!(t.rows.len(), 3);
        assert_eq!(t.cols(), 4);
        assert_eq!(t.total_width(), 468.0);
        let huge = Table::new(1_000_000, 1000, 100.0);
        assert_eq!(huge.rows.len(), MAX_ROWS);
        assert_eq!(huge.cols(), MAX_COLS);
    }

    #[test]
    fn row_col_ops() {
        let mut t = Table::new(2, 2, 200.0);
        t.insert_row(1, 0);
        assert_eq!(t.rows.len(), 3);
        t.insert_col(1);
        assert_eq!(t.cols(), 3);
        assert!(t.rows.iter().all(|r| r.cells.len() == 3));
        t.delete_col(0);
        assert_eq!(t.cols(), 2);
        t.delete_row(0);
        assert_eq!(t.rows.len(), 2);
        t.delete_row(99);
        t.delete_col(99);
    }

    #[test]
    fn merge_and_split() {
        let mut t = Table::new(2, 3, 300.0);
        t.merge_right(0, 0, 1);
        assert_eq!(t.rows[0].cells.len(), 2);
        assert_eq!(t.rows[0].cells[0].span(), 2);
        assert_eq!(t.cell_at_grid(0, 1), Some(0));
        assert_eq!(t.grid_col(0, 1), 2);
        t.insert_col(1);
        assert_eq!(t.rows[0].cells[0].span(), 3);
        t.split_cell(0, 0, 3);
        assert_eq!(t.rows[0].cells.len(), 4);
        let mut v = Table::new(3, 2, 100.0);
        v.merge(0, 2, 0, 0);
        assert_eq!(v.rows[0].cells[0].props.vmerge, VMerge::Restart);
        assert_eq!(v.rows[2].cells[0].props.vmerge, VMerge::Continue);
    }

    /// The columns a row leaves out before its first cell and after its last are the grid's: an edit
    /// of a column there touches no cell of the row.
    #[test]
    fn columns_a_row_leaves_out() {
        let table = || {
            let mut t = Table::new(3, 3, 300.0);
            for (r, row) in t.rows.iter_mut().enumerate() {
                for (c, cell) in row.cells.iter_mut().enumerate() {
                    cell.blocks = vec![para_block(Paragraph::with_text(&format!("r{r}c{c}"), Default::default()))];
                }
            }
            t.rows[1].cells.remove(0);
            t.rows[1].props.columns_before = 1;
            t.rows[2].cells.pop();
            t.rows[2].props.columns_after = 1;
            t
        };
        let shape = |t: &Table| -> Vec<(usize, Vec<String>, usize)> {
            let text = |c: &Cell| c.blocks[0].as_para().unwrap().text.clone();
            t.rows.iter().map(|r| (r.props.columns_before, r.cells.iter().map(text).collect(), r.props.columns_after)).collect()
        };
        let row = |before, cells: &[&str], after| (before, cells.iter().map(|c| c.to_string()).collect::<Vec<_>>(), after);
        let mut t = table();
        t.delete_col(0);
        assert_eq!(shape(&t), [row(0, &["r0c1", "r0c2"], 0), row(0, &["r1c1", "r1c2"], 0), row(0, &["r2c1"], 1)]);
        let mut t = table();
        t.delete_col(1);
        assert_eq!(shape(&t), [row(0, &["r0c0", "r0c2"], 0), row(1, &["r1c2"], 0), row(0, &["r2c0"], 1)]);
        let mut t = table();
        t.delete_col(2);
        assert_eq!(shape(&t), [row(0, &["r0c0", "r0c1"], 0), row(1, &["r1c1"], 0), row(0, &["r2c0", "r2c1"], 0)]);
        let mut t = table();
        t.insert_col(0);
        assert_eq!(shape(&t), [row(0, &["", "r0c0", "r0c1", "r0c2"], 0), row(2, &["r1c1", "r1c2"], 0), row(0, &["", "r2c0", "r2c1"], 1)]);
        let mut t = table();
        t.insert_col(3);
        assert_eq!(shape(&t), [row(0, &["r0c0", "r0c1", "r0c2", ""], 0), row(1, &["r1c1", "r1c2", ""], 0), row(0, &["r2c0", "r2c1"], 2)]);
        // Split into more cells than the grid has columns there: the rows that leave columns out
        // still do, and get no more cells than asked for.
        let mut t = table();
        t.split_cell(1, 0, 2);
        assert_eq!(shape(&t)[1], row(1, &["r1c1", "", "r1c2"], 0));
        assert!(
            t.rows.iter().all(|r| r.props.columns_before + r.cells.iter().map(Cell::span).sum::<usize>() + r.props.columns_after == t.grid.len())
        );
    }
}
