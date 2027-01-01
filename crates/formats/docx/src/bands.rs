//! The bands of a table's style, and the conditional formats a table's rows and cells name
//! (`w:cnfStyle` of `w:trPr` and `w:tcPr`, ECMA-376 §17.4.7).
//!
//! A table whose rows or cells name the formats they have, none of them a band, shows no bands,
//! whatever its look allows. So the rows and cells of a table that shows bands are written with
//! theirs: in a file that names other formats they are still seen.

use kition_doc_doc::CharProps;
use kition_doc_doc::styles::StyleSheet;
use kition_doc_doc::table::Table;

use crate::xml::{El, W};

/// How many rows are in a band, of a table that shows its style's row bands, and whether it shows the
/// style's column bands.
#[derive(Clone, Copy, Default)]
pub(crate) struct Bands {
    rows: Option<usize>,
    columns: bool,
}

impl Bands {
    /// The bands `table`, of `rows` rows, shows.
    pub(crate) fn of(table: &Table, rows: usize, styles: &StyleSheet) -> Bands {
        let look = table.props.look;
        if !(look.banded_rows || look.banded_columns) || rows < 2 {
            return Bands::default();
        }
        let Some(style) = table.props.style.as_deref().and_then(|id| styles.table_style(id)).map(|s| s.parts) else { return Bands::default() };
        let plain = CharProps::default();
        let rows = style.band_fill.is_some() || style.band_borders.is_some() || style.band_chr != plain;
        let columns = style.col_band_fill.is_some() || style.col_band_borders.is_some() || style.col_band_chr != plain;
        Bands {
            rows: (look.banded_rows && rows).then(|| style.band_size.unwrap_or(1).clamp(1, 1000) as usize),
            columns: look.banded_columns && columns,
        }
    }

    /// Writes the band row `row` of `table` is in.
    pub(crate) fn name_row(self, w: &mut W, table: &Table, row: usize) {
        let look = table.props.look;
        let apart = (look.header_row && row == 0) || (look.total_row && row + 1 == table.rows.len());
        if let Some(size) = self.rows.filter(|_| !apart) {
            let odd = (row.saturating_sub(usize::from(look.header_row)) / size).is_multiple_of(2);
            name(w, if odd { ("000000100000", "w:oddHBand") } else { ("000000010000", "w:evenHBand") });
        }
    }

    /// Writes the band cell `cell` of row `row` of `table` is in.
    pub(crate) fn name_cell(self, w: &mut W, table: &Table, row: usize, cell: usize) {
        if !self.columns {
            return;
        }
        if let Some(from) = table.grid_col(row, cell).checked_sub(usize::from(table.props.look.first_column)) {
            name(w, if from.is_multiple_of(2) { ("000010000000", "w:oddVBand") } else { ("000001000000", "w:evenVBand") });
        }
    }
}

fn name(w: &mut W, (digits, format): (&str, &str)) {
    w.empty("w:cnfStyle", &[("w:val", digits), (format, "1")]);
}

/// Turns off the bands of `table` that none of its `rows`, which name formats, is in.
pub(crate) fn drop_unnamed<'a>(table: &mut Table, styles: &StyleSheet, rows: impl ExactSizeIterator<Item = &'a El>) {
    let bands = Bands::of(table, rows.len(), styles);
    if bands.rows.is_none() && !bands.columns {
        return;
    }
    if let Some((rows, columns)) = named(rows) {
        table.props.look.banded_rows &= rows || bands.rows.is_none();
        table.props.look.banded_columns &= columns || !bands.columns;
    }
}

/// Whether any of `rows`, or a cell of them, names a row band, and a column band. `None` when none
/// names a format at all.
fn named<'a>(rows: impl Iterator<Item = &'a El>) -> Option<(bool, bool)> {
    let mut found = None;
    for row in rows {
        let cells = row.children("w:tc").filter_map(|cell| cell.child("w:tcPr"));
        for named in row.child("w:trPr").into_iter().chain(cells).filter_map(|props| props.child("w:cnfStyle")) {
            // One digit for each format, the bands' after those of the first and last row and column.
            let digit = |at: usize| named.attr("w:val").and_then(|v| v.as_bytes().get(at)) == Some(&b'1');
            let on = |name: &str, at: usize| named.attr(name).map_or(digit(at), |v| matches!(v, "1" | "true" | "on"));
            let (rows, columns) = found.get_or_insert((false, false));
            *columns |= on("w:oddVBand", 4) || on("w:evenVBand", 5);
            *rows |= on("w:oddHBand", 6) || on("w:evenHBand", 7);
        }
    }
    found
}
