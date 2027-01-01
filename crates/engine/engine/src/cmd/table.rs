//! Table Design and Table Layout tabs.

use kition_doc_doc::props::{Align, Border, BorderStyle, Borders, HeightRule, TextDirection, VAlign};
use kition_doc_doc::table::{MAX_COLS, MAX_ROWS};
use kition_doc_doc::{Block, Paragraph, Path, Pos, RevisionKind, StoryRef, Table, Wrapper, WrapperKind, para_block};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// The nine points of a box, as their words, for an error.
pub(crate) const NINE_POINTS: &str = "topLeft, top, topRight, left, center, right, bottomLeft, bottom, bottomRight";

fn in_table(s: &Session) -> Option<&'static str> {
    if s.sel.focus.path.cell().is_some() { None } else { Some("the cursor isn't in a table") }
}

pub fn specs() -> Vec<CommandSpec> {
    let t = |c: CommandSpec| c.when(in_table);
    vec![
        t(CommandSpec::new("table.insertRowAbove", "Insert Above", "Table Layout › Rows & Columns", |s, v| row(s, "table.insertRowAbove", v))
            .params(NEW_ROWS)),
        t(CommandSpec::new("table.insertRowBelow", "Insert Below", "Table Layout › Rows & Columns", |s, v| row(s, "table.insertRowBelow", v))
            .params(NEW_ROWS)),
        t(CommandSpec::new("table.insertColumnLeft", "Insert Left", "Table Layout › Rows & Columns", |s, _| col(s, false))),
        t(CommandSpec::new("table.insertColumnRight", "Insert Right", "Table Layout › Rows & Columns", |s, _| col(s, true))),
        t(CommandSpec::new("table.deleteRow", "Delete Rows", "Table Layout › Rows & Columns › Delete", del_row)),
        t(CommandSpec::new("table.deleteColumn", "Delete Columns", "Table Layout › Rows & Columns › Delete", del_col)),
        t(CommandSpec::new("table.deleteTable", "Delete Table", "Table Layout › Rows & Columns › Delete", del_table)),
        t(CommandSpec::new("table.deleteCells", "Delete Cells", "Table Layout › Rows & Columns › Delete", |s, _| {
            let (tp, r, c) = cell(s)?;
            let story = s.sel.focus.story;
            let t = s.doc.table_mut(story, &tp)?;
            if let Some(row) = t.rows.get_mut(r)
                && row.cells.len() > 1
                && c < row.cells.len()
            {
                row.cells.remove(c);
            }
            fix_caret(s, &tp, r, 0)
        })),
        t(CommandSpec::new("table.merge", "Merge Cells", "Table Layout › Merge", merge)),
        t(CommandSpec::new("table.split", "Split Cells", "Table Layout › Merge", |s, v| {
            let n = p::u64(v, "columns").unwrap_or(2).clamp(1, 63) as usize;
            let (tp, r, c) = cell(s)?;
            s.doc.table_mut(s.sel.focus.story, &tp)?.split_cell(r, c, n);
            fix_caret(s, &tp, r, c)
        })
        .params(r#"{"columns"?: n}"#)),
        t(CommandSpec::new("table.splitTable", "Split Table", "Table Layout › Merge", split_table)),
        t(CommandSpec::new("table.style", "Table Styles", "Table Design › Table Styles", |s, v| {
            let st = p::req_str(v, "style")?;
            let id = super::table_style::table_style_id(s, st).ok_or_else(|| super::table_style::no_table_style(st))?;
            with_table(s, |t| t.props.style = Some(id.clone()))
        })
        .params(r#"{"style": string}"#)),
        t(CommandSpec::new("table.look", "Table Style Options", "Table Design › Table Style Options", |s, v| {
            let set = |k: &str, cur: bool| p::bool(v, k).unwrap_or(cur);
            with_table(s, |t| {
                let l = &mut t.props.look;
                l.header_row = set("headerRow", l.header_row);
                l.total_row = set("totalRow", l.total_row);
                l.banded_rows = set("bandedRows", l.banded_rows);
                l.first_column = set("firstColumn", l.first_column);
                l.last_column = set("lastColumn", l.last_column);
                l.banded_columns = set("bandedColumns", l.banded_columns);
            })
        })
        .params(
            r#"{"headerRow"?: bool, "totalRow"?: bool, "bandedRows"?: bool, "firstColumn"?: bool, "lastColumn"?: bool, "bandedColumns"?: bool}"#,
        )),
        t(CommandSpec::new("table.shading", "Shading", "Table Design › Table Styles", |s, v| {
            let c = p::fill(v, "color")?;
            with_cells(s, |cl| {
                cl.props.shading.clone_from(&c);
                cl.props.shading_kept = None;
            })
        })
        .params(r##"{"color": {"rgb": "#RRGGBB"} | {"theme": "accent1"} | null}"##)),
        t(CommandSpec::new("table.borders", "Borders", "Table Design › Borders", borders)
            .params(r##"{"kind": "all|outside|inside|none|top|bottom|left|right", "width"?: pt, "color"?: {"rgb": "#RRGGBB"} | {"theme": "accent1"}} (the selected cells' edges; the table's with the whole table selected or a caret in it)"##)),
        t(CommandSpec::new("table.cellAlign", "Alignment", "Table Layout › Alignment", |s, v| {
            let (h, va) = match p::str(v, "value").unwrap_or("topLeft") {
                "topLeft" => (Align::Left, VAlign::Top),
                "top" => (Align::Center, VAlign::Top),
                "topRight" => (Align::Right, VAlign::Top),
                "left" => (Align::Left, VAlign::Center),
                "center" => (Align::Center, VAlign::Center),
                "right" => (Align::Right, VAlign::Center),
                "bottomLeft" => (Align::Left, VAlign::Bottom),
                "bottom" => (Align::Center, VAlign::Bottom),
                "bottomRight" => (Align::Right, VAlign::Bottom),
                x => return Err(CmdError::Params(format!("table.cellAlign: `value` is one of {NINE_POINTS}; got `{x}`"))),
            };
            with_cells(s, |cl| {
                cl.props.vertical_align = va;
                for b in &mut cl.blocks {
                    if let Block::Para(p) = std::sync::Arc::make_mut(b) {
                        p.props.align = Some(h);
                        p.touch();
                    }
                }
            })
        })
        .params(r#"{"value": "topLeft|top|topRight|left|center|right|bottomLeft|bottom|bottomRight"}"#)),
        t(CommandSpec::new("table.textDirection", "Text Direction", "Table Layout › Alignment", text_direction)
            .params(r#"{"value"?: "horizontal|down|up"} (default: the next direction after the caret cell's)"#)),
        t(CommandSpec::new("table.autofit", "AutoFit", "Table Layout › Cell Size", autofit).params(r#"{"mode": "contents|window|fixed", "column"?: n} (`column` with contents: only that grid column fits its text, the others keep their laid-out widths)"#)),
        t(CommandSpec::new("table.distributeColumns", "Distribute Columns", "Table Layout › Cell Size", |s, _| {
            with_table(s, |t| {
                let total: f32 = t.grid.iter().sum();
                let n = t.grid.len().max(1) as f32;
                t.grid.iter_mut().for_each(|g| *g = total / n);
                sync_cell_widths(t);
            })
        })),
        t(CommandSpec::new("table.distributeRows", "Distribute Rows", "Table Layout › Cell Size", |s, _| {
            with_table(s, |t| {
                let h = t.rows.iter().filter_map(|r| r.props.height).fold(0.0f32, f32::max).max(18.0);
                for r in &mut t.rows {
                    r.props.height = Some(h);
                }
            })
        })),
        t(CommandSpec::new("table.columnWidth", "Table Column Width", "Table Layout › Cell Size", column_width).params(
            r#"{"width": pt} | {"by": pt, "column"?: n, "next"?: bool} (the caret cell's column; the table's preferred width is cleared so the column gets exactly this. `by` moves the right border of grid column `column` (the caret cell's last) by that many points, the columns as laid out: with `next` the column after it gives up what it gains, so the table keeps its width (a dragged border))"#,
        )),
        t(CommandSpec::new("table.rowHeight", "Table Row Height", "Table Layout › Cell Size", |s, v| {
            let h = p::req_f32(v, "height")?.clamp(1.0, 1584.0);
            let rule = match p::str(v, "rule") {
                None | Some("atLeast") => HeightRule::AtLeast,
                Some("exact") => HeightRule::Exact,
                Some(x) => return Err(CmdError::Params(format!("table.rowHeight: `rule` is one of atLeast, exact; got `{x}`"))),
            };
            let (tp, r, _) = cell(s)?;
            // Row `row` (a dragged border: an exact height stays exact), else every selected row
            // (the whole table when it is selected), else the caret's.
            let (rows, rule): (Vec<usize>, HeightRule) = match v.get("row") {
                Some(_) => {
                    let row = p::u64(v, "row").and_then(|r| usize::try_from(r).ok()).ok_or_else(|| CmdError::Params("`row` is a row index".into()))?;
                    let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
                    let Some(current) = t.rows.get(row).map(|x| x.props.height_rule) else {
                        return Err(CmdError::Params(format!("the table has no row {row}")));
                    };
                    let rule = if p::str(v, "rule").is_none() && current == HeightRule::Exact { HeightRule::Exact } else { rule };
                    (vec![row], rule)
                }
                None => (selected_cells(s).into_iter().map(|(r, _)| r).chain(std::iter::once(r)).collect(), rule),
            };
            with_table(s, |t| {
                for &r in &rows {
                    if let Some(row) = t.rows.get_mut(r) {
                        row.props.height = Some(h);
                        row.props.height_rule = rule;
                    }
                }
            })
        })
        .params(r#"{"height": pt, "rule"?: "atLeast|exact", "row"?: n} (row `row` of the caret's table, else the selected rows, or the caret's)"#)),
        t(CommandSpec::new("table.repeatHeader", "Repeat Header Rows", "Table Layout › Data", |s, v| {
            let (_, r, _) = cell(s)?;
            let on = p::bool(v, "value");
            with_table(s, |t| {
                if let Some(row) = t.rows.get_mut(r) {
                    row.props.header = on.unwrap_or(!row.props.header);
                }
            })
        })),
        t(CommandSpec::new("table.sort", "Sort", "Table Layout › Data", sort_table)
            .params(r#"{"column"?: n, "descending"?: bool, "header"?: bool}"#)),
        t(CommandSpec::new("table.toText", "Convert to Text", "Table Layout › Data", to_text).params(r#"{"separator"?: "tab|comma|paragraph"}"#)),
        t(CommandSpec::new("table.formula", "Formula", "Table Layout › Data", formula).params(r#"{"formula"?: string (=SUM(ABOVE) by default)}"#)),
        t(CommandSpec::new("table.selectTable", "Select Table", "Table Layout › Table › Select", |s, _| {
            let (tp, _, _) = cell(s)?;
            select_cells(s, &tp, None)
        })
        .pure()),
        t(CommandSpec::new("table.selectRow", "Select Row", "Table Layout › Table › Select", |s, _| {
            let (tp, r, _) = cell(s)?;
            select_cells(s, &tp, Some((r, None)))
        })
        .pure()),
        t(CommandSpec::new("table.selectCell", "Select Cell", "Table Layout › Table › Select", |s, _| {
            let (tp, r, c) = cell(s)?;
            select_cells(s, &tp, Some((r, Some(c))))
        })
        .pure()),
        t(CommandSpec::new("table.properties", "Properties", "Table Layout › Table", properties)
            // Without settings it only answers the current ones (the Table Properties dialog's
            // start): no undo step, no unsaved change.
            // and a value written as it was read changes nothing either.
            .moves_only_when(|s, v| property_changes(s, v).is_ok_and(|c| c.is_empty()))
            .params(
            r#"{"align"?: "left|center|right", "width"?: pt | {"share": number (a fraction of the text column, 0.01 to 1)} | null, "indent"?: pt, "cellInsets"?: {left?, top?, right?, bottom?} (pt), …the table's other members as read, "row"?: {"height"?: {"points": pt} | {"atLeast": pt} | null (automatic), "repeatHeader"?: bool, "allowSplit"?: bool, …}, "cell"?: {"width"?: pt | {"share": number} | null, "verticalAlign"?: "top|center|bottom", "wrap"?: bool, …}, "columnWidth"?: pt} (what it answers without settings; row, column and cell are the caret's)"#,
        )),
        CommandSpec::new("table.fromText", "Convert Text to Table", "Insert › Tables", from_text).params(r#"{"separator"?: "tab|comma"}"#),
        CommandSpec::new("table.quick", "Quick Tables", "Insert › Tables", quick_table).params(r#"{"kind"?: "calendar|tabular|matrix"}"#),
    ]
}

/// Table Layout › AutoFit: Contents sizes the columns to their text, Window spreads them across
/// the text column, Fixed keeps the widths as they are.
fn autofit(s: &mut Session, v: &Value) -> CmdResult {
    let mode = p::str(v, "mode").unwrap_or("window");
    let (tp, _, _) = cell(s)?;
    let story = s.sel.focus.story;
    let tw = super::page::sect(s).text_width();
    match mode {
        "fixed" => with_table(s, |t| t.props.fixed = true),
        "contents" => {
            let t = s.doc.table(story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
            let avail = (tw - t.props.indent.filter(|i| i.is_finite()).unwrap_or(0.0).max(0.0)).max(72.0);
            if v.get("column").is_some() {
                // One column fits its text (a double click on its right border); the others keep
                // the widths they are laid out with, so the table's width changes.
                let g = p::u64(v, "column").and_then(|g| usize::try_from(g).ok()).filter(|g| *g < t.grid.len());
                let g = g.ok_or_else(|| CmdError::Params("`column` is a grid column of the table".into()))?;
                let fit = kition_doc_layout::measure_table_columns(&s.doc, t).get(g).map(|(_, most)| *most).unwrap_or(0.0);
                let grid = laid_out_grid(s, &tp);
                return with_table(s, |t| {
                    if let Some(grid) = grid.as_ref().filter(|grid| grid.len() == t.grid.len()) {
                        t.grid.clone_from(grid);
                    }
                    if let Some(w) = t.grid.get_mut(g) {
                        *w = fit.clamp(6.0, avail.max(6.0));
                    }
                    t.props.fixed = false;
                    t.props.width = None;
                    t.props.width_pct = None;
                    sync_cell_widths(t);
                });
            }
            let widths = kition_doc_layout::autofit_widths(&kition_doc_layout::measure_table_columns(&s.doc, t), avail);
            with_table(s, |t| {
                t.props.fixed = false;
                t.props.width = None;
                t.props.width_pct = None;
                t.grid = widths.iter().map(|w| w.max(6.0)).collect();
                sync_cell_widths(t);
            })
        }
        _ => with_table(s, |t| {
            t.props.fixed = false;
            t.props.width_pct = Some(100.0);
            let n = t.grid.len().max(1) as f32;
            t.grid.iter_mut().for_each(|g| *g = tw / n);
            sync_cell_widths(t);
        }),
    }
}

/// Give every cell the width of the grid columns it spans, so the cells' preferred widths
/// (saved to .docx) agree with the grid.
pub(crate) fn sync_cell_widths(t: &mut Table) {
    let grid = t.grid.clone();
    for row in &mut t.rows {
        let mut g = row.props.columns_before;
        for c in &mut row.cells {
            let span = c.span();
            let w: f32 = grid.get(g..g.saturating_add(span).min(grid.len())).unwrap_or(&[]).iter().sum();
            if w > 0.0 {
                c.props.width = Some(w);
            }
            g += span;
        }
    }
}

/// Table Layout › Width, or a dragged column border (`by`; see the command's params).
fn column_width(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    if v.get("by").is_none() {
        let w = p::req_f32(v, "width")?.clamp(6.0, 1584.0);
        return with_table(s, |t| set_column_width(t, r, c, w));
    }
    let by = p::f32(v, "by").filter(|b| b.is_finite()).ok_or_else(|| CmdError::Params("`by` is a number of points".into()))?.clamp(-1584.0, 1584.0);
    let next = p::bool(v, "next").unwrap_or(false);
    let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let g = match v.get("column") {
        Some(_) => p::u64(v, "column").and_then(|g| usize::try_from(g).ok()),
        None => {
            let span = t.rows.get(r).and_then(|row| row.cells.get(c)).map_or(1, |cell| cell.span().max(1));
            Some(t.grid_col(r, c) + span - 1)
        }
    };
    let g = g.filter(|g| *g < t.grid.len()).ok_or_else(|| CmdError::Params("`column` is a grid column of the table".into()))?;
    let grid = laid_out_grid(s, &tp);
    with_table(s, |t| {
        if let Some(grid) = grid.as_ref().filter(|grid| grid.len() == t.grid.len()) {
            t.grid.clone_from(grid);
        }
        let Some(w) = t.grid.get(g).copied() else { return };
        // Neither column gets narrower than 6 points, nor wider than 22 inches.
        let mut d = by.max(MIN_COLUMN - w).min(MAX_COLUMN - w);
        if next && let Some(n) = t.grid.get(g + 1).copied() {
            d = d.min(n - MIN_COLUMN).max(n - MAX_COLUMN);
            if let Some(x) = t.grid.get_mut(g + 1) {
                *x = n - d;
            }
        }
        if let Some(x) = t.grid.get_mut(g) {
            *x = w + d;
        }
        t.props.width = None;
        t.props.width_pct = None;
        sync_cell_widths(t);
    })
}

/// The narrowest and the widest a column gets by hand (points).
const MIN_COLUMN: f32 = 6.0;
const MAX_COLUMN: f32 = 1584.0;

/// The widths of the table's grid columns as its first row is laid out (they can differ from the
/// stored grid: a preferred table width, automatic fitting), when every grid column has a cell
/// edge on both sides somewhere in the rows on that page.
fn laid_out_grid(s: &mut Session, tp: &Path) -> Option<Vec<f32>> {
    let story = s.sel.focus.story;
    let l = s.layout();
    let t = s.doc.table(story, tp)?;
    let n = t.grid.len();
    let (start, _) = super::cells::cell_ends(&s.doc, story, tp, 0, 0)?;
    let page = l.caret_on(&start, s.page_hint)?.page;
    let mut edges: Vec<Option<f32>> = vec![None; n + 1];
    for (_, r, c, rect) in l.table_cells(story, tp, page..=page) {
        let g = t.grid_col(r, c);
        let span = t.rows.get(r).and_then(|row| row.cells.get(c)).map_or(1, |cell| cell.span().max(1));
        if let Some(e) = edges.get_mut(g) {
            e.get_or_insert(rect.x);
        }
        if let Some(e) = edges.get_mut(g + span) {
            e.get_or_insert(rect.x + rect.w);
        }
    }
    let edges: Vec<f32> = edges.into_iter().collect::<Option<_>>()?;
    let widths: Vec<f32> = edges.windows(2).filter_map(|w| Some(w.get(1)? - w.first()?)).collect();
    (widths.len() == n && widths.iter().all(|w| w.is_finite() && *w > 0.0)).then_some(widths)
}

/// Set the width of the grid column cell `c` of row `r` starts in. The table's preferred width
/// goes, so the layout doesn't scale the column back.
fn set_column_width(t: &mut Table, r: usize, c: usize, w: f32) {
    let g = t.grid_col(r, c);
    if let Some(x) = t.grid.get_mut(g) {
        *x = w;
        t.props.width = None;
        t.props.width_pct = None;
        sync_cell_widths(t);
    }
}

/// The table members `table.properties` reads and takes (the stored table properties), beside
/// `row`, `cell` and `columnWidth`.
const TABLE_MEMBERS: [&str; 19] = [
    "style",
    "width",
    "align",
    "indent",
    "borders",
    "cellInsets",
    "cellSpacing",
    "fixed",
    "headerRow",
    "totalRow",
    "bandedRows",
    "bandedColumns",
    "firstColumn",
    "lastColumn",
    "fill",
    "caption",
    "shadingKept",
    "float",
    "formatChange",
];

/// The flat settings `table.properties` took before it took what it reads, and where each is now.
const FLAT_SETTINGS: [(&str, &str); 7] = [
    ("shading", "\"fill\": a colour"),
    ("rowHeight", "\"row\": {\"height\": {\"points\" | \"atLeast\"} | null}"),
    ("rowHeightRule", "\"row\": {\"height\": {\"points\" | \"atLeast\"} | null}"),
    ("allowBreak", "\"row\": {\"allowSplit\": bool}"),
    ("cellWidth", "\"cell\": {\"width\": pt | {\"share\"} | null}"),
    ("verticalAlign", "\"cell\": {\"verticalAlign\": \"top|center|bottom\"}"),
    ("widthShare", "\"width\": {\"share\": a fraction of the text column}"),
];

/// The members of `row` and `cell` stored under another name or form, and the one they take.
const OLD_MEMBERS: [(&str, &str); 7] = [
    ("cell.shading", "\"fill\": a colour"),
    ("cell.span", "`columnSpan`, how the cells are merged: use table.merge or table.split"),
    ("row.heightRule", "\"height\": {\"points\"} (exactly) or {\"atLeast\"}, null for automatic"),
    ("row.header", "\"repeatHeader\": bool"),
    ("row.cantSplit", "\"allowSplit\": bool (the opposite)"),
    ("cell.widthShare", "\"width\": {\"share\": a fraction of the table's width}"),
    ("cell.noWrap", "\"wrap\": bool (the opposite)"),
];

/// What `table.properties` with `v` changes in the caret's table: its properties, the caret's
/// row's and cell's, and the width of the caret's grid column. A member given with the value it
/// has (a readout written back) changes nothing.
#[derive(Default)]
struct PropertyChanges {
    table: Option<kition_doc_doc::props::TableProps>,
    /// The table members `table` changes.
    table_members: Vec<String>,
    row: Option<kition_doc_doc::props::RowProps>,
    cell: Option<kition_doc_doc::props::CellProps>,
    column_width: Option<f32>,
}

impl PropertyChanges {
    fn is_empty(&self) -> bool {
        self.table.is_none() && self.row.is_none() && self.cell.is_none() && self.column_width.is_none()
    }
}

/// `current` with the members of `given` that differ from it written over it (`null` takes a
/// member out), or `None` when every member given is as it is. Answers the names of the members
/// changed too.
fn patched(current: &Value, given: &serde_json::Map<String, Value>) -> Option<(Value, Vec<String>)> {
    let mut out = current.as_object().cloned().unwrap_or_default();
    let mut changed = Vec::new();
    for (key, value) in given {
        if out.get(key).unwrap_or(&Value::Null) == value {
            continue;
        }
        if value.is_null() {
            out.remove(key);
        } else {
            out.insert(key.clone(), value.clone());
        }
        changed.push(key.clone());
    }
    (!changed.is_empty()).then_some((Value::Object(out), changed))
}

/// A size `name` that was changed: finite, and kept between `lo` and `hi`.
fn size_in(name: &str, value: Option<f32>, lo: f32, hi: f32) -> Result<Option<f32>, CmdError> {
    match value {
        Some(v) if !v.is_finite() => Err(CmdError::Params(format!("table.properties: `{name}` is a number of points; got {v}"))),
        v => Ok(v.map(|v| v.clamp(lo, hi))),
    }
}

fn property_changes(s: &Session, v: &Value) -> Result<PropertyChanges, CmdError> {
    use kition_doc_doc::props::{CellProps, RowProps, TableProps};
    let shape = r#"it takes what it reads: the table's members, "row": {…}, "cell": {…}, "columnWidth""#;
    let Some(params) = v.as_object() else { return Ok(PropertyChanges::default()) };
    if let Some((old, new)) = FLAT_SETTINGS.iter().find(|(old, _)| params.contains_key(*old)) {
        return Err(CmdError::Params(format!("table.properties: `{old}` is {new} ({shape})")));
    }
    if let Some(key) = params.keys().find(|k| !TABLE_MEMBERS.contains(&k.as_str()) && !["row", "cell", "columnWidth"].contains(&k.as_str())) {
        return Err(CmdError::Params(format!(
            "table.properties: no member `{key}`; {shape}, where the table's members are {}",
            TABLE_MEMBERS.join(", ")
        )));
    }
    if params.is_empty() {
        return Ok(PropertyChanges::default());
    }
    let (tp, r, c) = cell(s)?;
    let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let bad = |what: &str, e: serde_json::Error| CmdError::Params(format!("table.properties: {what}: {e}"));
    let mut changes = PropertyChanges::default();
    // The table.
    let given: serde_json::Map<String, Value> =
        params.iter().filter(|(k, _)| TABLE_MEMBERS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    p::understood::<TableProps>(&Value::Object(given.clone()), "", shape)?;
    let current = serde_json::to_value(&t.props).unwrap_or(Value::Null);
    if let Some((value, changed)) = patched(&current, &given) {
        let mut props: TableProps = serde_json::from_value(value).map_err(|e| bad("the table's members", e))?;
        changes.table_members.clone_from(&changed);
        let changed = |k: &str| changed.iter().any(|c| c == k);
        if changed("width") {
            // Points or a share of the text column, one or the other.
            props.width = size_in("width", props.width, 6.0, 1584.0)?;
            props.width_pct = size_in("width.share", props.width_pct, 1.0, 100.0)?;
        }
        if changed("indent") {
            props.indent = size_in("indent", props.indent, -1584.0, 1584.0)?;
        }
        changes.table = Some(props);
    }
    // The caret's row and cell.
    let object = |name: &str| -> Result<Option<&serde_json::Map<String, Value>>, CmdError> {
        match params.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Object(members)) => {
                if let Some((old, new)) = OLD_MEMBERS
                    .iter()
                    .find(|(old, _)| old.strip_prefix(name).and_then(|k| k.strip_prefix('.')).is_some_and(|k| members.contains_key(k)))
                {
                    return Err(CmdError::Params(format!("table.properties: `{old}` is {new}")));
                }
                Ok(Some(members))
            }
            Some(other) => Err(CmdError::Params(format!("table.properties: `{name}` is an object, as `table.properties` reads it; got {other}"))),
        }
    };
    let row = t.rows.get(r);
    let (given_row, given_cell) = (object("row")?, object("cell")?);
    if let Some(given) = given_row {
        p::understood::<RowProps>(&Value::Object(given.clone()), "row", shape)?;
    }
    if let Some(given) = given_cell {
        p::understood::<CellProps>(&Value::Object(given.clone()), "cell", shape)?;
    }
    if let (Some(given), Some(row)) = (given_row, row)
        && let Some((value, changed)) = patched(&serde_json::to_value(&row.props).unwrap_or(Value::Null), given)
    {
        let mut props: RowProps = serde_json::from_value(value).map_err(|e| bad("`row`", e))?;
        if changed.iter().any(|k| k == "height") {
            props.height = size_in("row.height", props.height, 1.0, 1584.0)?;
        }
        changes.row = Some(props);
    }
    if let (Some(given), Some(cl)) = (given_cell, row.and_then(|row| row.cells.get(c)))
        && let Some((value, changed)) = patched(&serde_json::to_value(&cl.props).unwrap_or(Value::Null), given)
    {
        if let Some(k) = changed.iter().find(|k| *k == "columnSpan" || *k == "vmerge") {
            return Err(CmdError::Params(format!(
                "table.properties: `cell.{k}` is how the cells are merged: use table.merge or table.split (give it as read, or leave it out)"
            )));
        }
        let mut props: CellProps = serde_json::from_value(value).map_err(|e| bad("`cell`", e))?;
        if changed.iter().any(|k| k == "width") {
            props.width = size_in("cell.width", props.width, 6.0, 1584.0)?;
            props.width_pct = size_in("cell.width.share", props.width_pct, 1.0, 100.0)?;
        }
        changes.cell = Some(props);
    }
    match params.get("columnWidth") {
        None | Some(Value::Null) => {}
        Some(w) => {
            let w = w
                .as_f64()
                .map(|w| w as f32)
                .filter(|w| w.is_finite())
                .ok_or_else(|| CmdError::Params(format!("table.properties: `columnWidth` is the caret's column's width in points; got {w}")))?;
            if t.grid.get(t.grid_col(r, c)).is_none_or(|now| json!(now) != json!(w)) {
                changes.column_width = Some(w.clamp(6.0, 1584.0));
            }
        }
    }
    Ok(changes)
}

/// Table Properties: what it reads (the table's properties, the caret's `row`, `cell` and
/// `columnWidth`) is what it takes, in one undoable step; a value written as it was read changes
/// nothing. Without any setting it answers the current values.
fn properties(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let changes = property_changes(s, v)?;
    if changes.is_empty() {
        let t = s.doc.table(s.sel.focus.story, &tp).cloned().unwrap_or_default();
        let mut out = serde_json::to_value(&t.props).unwrap_or(Value::Null);
        let row = t.rows.get(r);
        let cl = row.and_then(|x| x.cells.get(c));
        if let Some(o) = out.as_object_mut() {
            o.insert("row".into(), row.map(|x| serde_json::to_value(&x.props).unwrap_or(Value::Null)).unwrap_or(Value::Null));
            o.insert("columnWidth".into(), t.grid.get(t.grid_col(r, c)).map_or(Value::Null, |w| json!(w)));
            o.insert("cell".into(), cl.map(|x| serde_json::to_value(&x.props).unwrap_or(Value::Null)).unwrap_or(Value::Null));
        }
        return Ok(out);
    }
    with_table(s, |t| {
        // A column's width takes the table's preferred width away, unless the same call sets it.
        if let Some(w) = changes.column_width {
            set_column_width(t, r, c, w);
        }
        if let Some(props) = &changes.table {
            let (width, share) = (t.props.width, t.props.width_pct);
            t.props = props.clone();
            if changes.column_width.is_some() && !changes.table_members.iter().any(|k| k == "width") {
                (t.props.width, t.props.width_pct) = (width, share);
            }
        }
        if let Some(row) = t.rows.get_mut(r) {
            if let Some(props) = &changes.row {
                row.props = props.clone();
            }
            if let (Some(props), Some(cl)) = (&changes.cell, row.cells.get_mut(c)) {
                cl.props = props.clone();
            }
        }
    })
}

fn cell(s: &Session) -> Result<(Path, usize, usize), CmdError> {
    s.sel.focus.path.cell().ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))
}

fn with_table(s: &mut Session, f: impl Fn(&mut Table)) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    f(t);
    touch_cells(s, &tp)?;
    sel_result(s)
}

/// Selected cells: (row, cell) pairs covered by the selection (at least the caret's cell).
fn selected_cells(s: &Session) -> Vec<(usize, usize)> {
    let (a, b) = s.sel.ordered();
    let (Some((ta, ra, ca)), Some((tb, rb, cb))) = (a.path.cell(), b.path.cell()) else { return Vec::new() };
    if ta != tb {
        // Two tables: the cell the focus is in, in the focus's table (the commands act on it;
        // not the later end's cell, in the other table).
        return s.sel.focus.path.cell().map(|(_, r, c)| vec![(r, c)]).unwrap_or_default();
    }
    let (r0, r1) = (ra.min(rb), ra.max(rb));
    let (c0, c1) = (ca.min(cb), ca.max(cb));
    let mut v = Vec::new();
    for r in r0..=r1 {
        for c in c0..=c1 {
            v.push((r, c));
        }
    }
    v
}

fn with_cells(s: &mut Session, f: impl Fn(&mut kition_doc_doc::Cell)) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let cells = selected_cells(s);
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    for (r, c) in cells {
        if let Some(cl) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) {
            f(cl);
        }
    }
    touch_cells(s, &tp)?;
    sel_result(s)
}

/// Table Layout › Text Direction: turn the selected cells' text. Without a value it cycles the
/// caret cell's direction (horizontal → down → up) and gives every selected cell the result.
fn text_direction(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let dir = match p::str(v, "value") {
        Some("horizontal") => TextDirection::Horizontal,
        Some("down") => TextDirection::Down,
        Some("up") => TextDirection::Up,
        Some(x) => return Err(CmdError::Params(format!("table.textDirection: `value` is one of horizontal, down, up; got `{x}`"))),
        None => {
            let t = s.doc.table(s.sel.focus.story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
            t.rows.get(r).and_then(|row| row.cells.get(c)).map(|cl| cl.props.text_direction).unwrap_or_default().next()
        }
    };
    with_cells(s, |cl| cl.props.text_direction = dir)
}

/// Bump the revision of every paragraph in a table (table style changes alter their layout).
pub(crate) fn touch_cells(s: &mut Session, tp: &Path) -> Result<(), CmdError> {
    let story = s.sel.focus.story;
    let paths: Vec<Path> = s.doc.para_paths(story).into_iter().filter(|p| p.0.len() > tp.0.len() && p.0.starts_with(&tp.0)).collect();
    for p in paths {
        s.doc.para_mut(story, &p)?.touch();
    }
    Ok(())
}

fn fix_caret(s: &mut Session, tp: &Path, r: usize, c: usize) -> CmdResult {
    let story = s.sel.focus.story;
    let Some(t) = s.doc.table(story, tp) else {
        s.sel = Selection::caret(s.doc.clamp(&Pos { story, path: tp.clone(), off: 0 }));
        return sel_result(s);
    };
    let r = r.min(t.rows.len().saturating_sub(1));
    let c = c.min(t.rows.get(r).map(|x| x.cells.len().saturating_sub(1)).unwrap_or(0));
    let mut path = tp.0.clone();
    path.extend([r as u32, c as u32, 0]);
    s.sel = Selection::caret(Pos { story, path: Path(path), off: 0 });
    sel_result(s)
}

/// The mark of a row the author now inserts (or deletes) with Track Changes on.
fn row_mark(s: &mut Session, inserted: bool) -> Wrapper {
    let rev = super::new_revision(s, if inserted { RevisionKind::Insert } else { RevisionKind::Delete });
    let id = super::forms::last_wrapper_id(&s.doc).saturating_add(1);
    let date = s.doc.revisions.get(rev as usize).map(|r| r.date.clone()).unwrap_or_default();
    Wrapper::revision(id, inserted, &s.author, &date)
}

/// Inserts `n` rows like row `like` at `at`; with Track Changes on they are tracked insertions.
pub(super) fn insert_rows(s: &mut Session, story: StoryRef, tp: &Path, at: usize, like: usize, n: usize) -> Result<(), CmdError> {
    let mark = if s.doc.settings.track_changes { Some(row_mark(s, true)) } else { None };
    let t = s.doc.table_mut(story, tp)?;
    for _ in 0..n {
        let before = t.rows.len();
        t.insert_row(at, like);
        if t.rows.len() > before
            && let Some(row) = t.rows.get_mut(at.min(before))
        {
            row.wrap.extend(mark.clone());
        }
    }
    Ok(())
}

/// Deletes the rows `rows` of the table at `tp`, and the table when none is left. With Track Changes
/// on a row stays, marked deleted with its text, unless the author inserted it: as with text, that
/// one goes at once.
pub(super) fn delete_rows(s: &mut Session, story: StoryRef, tp: &Path, rows: impl DoubleEndedIterator<Item = usize>) -> Result<(), CmdError> {
    let tracking = s.doc.settings.track_changes;
    for r in rows.rev() {
        let Some(row) = s.doc.table(story, tp).and_then(|t| t.rows.get(r)) else { continue };
        let own = |w: &Wrapper| w.kind() == WrapperKind::Inserted && w.attr("w:author").as_deref() == Some(s.author.as_str());
        if tracking && !row.wrap.iter().any(own) {
            let (deleted, cells) = (row.wrap.iter().any(|w| w.kind() == WrapperKind::Deleted), row.cells.len());
            for c in 0..cells {
                if let Some((a, b)) = super::cells::cell_ends(&s.doc, story, tp, r, c) {
                    super::track_delete(s, &a, &b)?;
                }
            }
            if !deleted {
                let mark = row_mark(s, false);
                if let Some(row) = s.doc.table_mut(story, tp)?.rows.get_mut(r) {
                    row.wrap.push(mark);
                }
            }
            continue;
        }
        s.doc.table_mut(story, tp)?.delete_row(r);
    }
    if s.doc.table(story, tp).is_some_and(|t| t.rows.is_empty()) {
        s.doc.remove_block(story, tp)?;
    }
    Ok(())
}

const NEW_ROWS: &str = r#"{"cells"?: [[string]]}"#;
const NEW_ROWS_FORM: &str =
    r#"`cells` is the new rows' texts, a row of strings for each, a string for each cell: [["Desk", "120.00"], ["Lamp", "35.50"]]"#;

/// New rows that look as the caret's, above or below it: as many as rows are selected, or with
/// `cells` one for each row of texts, with those words in it. The answer's `rows` is how many.
fn row(s: &mut Session, command: &str, v: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let story = s.sel.focus.story;
    let wrong = |why: String| CmdError::Params(format!("{command}: {why}"));
    let texts = match v.get("cells").filter(|cells| !cells.is_null()) {
        Some(cells) => kition_office_core::ops::rows_of_texts(cells, NEW_ROWS_FORM).map_err(|error| wrong(error.message))?,
        None => Vec::new(),
    };
    let each = || texts.iter().enumerate().flat_map(|(i, row)| row.iter().enumerate().map(move |(j, text)| (i, j, text)));
    if let Some((i, j, text)) = each().find(|(_, _, text)| text.contains(['\n', '\r'])) {
        return Err(wrong(format!("`cells[{i}][{j}]` holds a line break ({text:?}); give each cell one paragraph of text")));
    }
    let selected = || selected_cells(s).iter().map(|x| x.0).collect::<std::collections::BTreeSet<_>>().len().max(1);
    let n = if texts.is_empty() { selected() } else { texts.len() };
    let table = s.doc.table(story, &tp).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table".into()))?;
    let columns = table.rows.get(r).map_or(0, |row| row.cells.len());
    if let Some((i, row)) = texts.iter().enumerate().find(|(_, row)| row.len() != columns) {
        let has = row.len();
        return Err(wrong(format!(
            "`cells[{i}]` has {has} texts, and the row at the caret has {columns} cells: give a text for each, \"\" for an empty one"
        )));
    }
    if table.rows.len() + n > kition_doc_doc::table::MAX_ROWS {
        return Err(wrong(format!("a table has at most {} rows", kition_doc_doc::table::MAX_ROWS)));
    }
    let at = if command == "table.insertRowBelow" { r + 1 } else { r };
    if let Some((i, j, _)) = each().find(|(_, j, text)| !text.is_empty() && table.joins_merge(at, r, *j)) {
        return Err(wrong(format!("`cells[{i}][{j}]` is part of the merged cell above it: write its words there and \"\" here")));
    }
    insert_rows(s, story, &tp, at, r, n)?;
    for (i, row) in texts.iter().enumerate() {
        for (j, text) in row.iter().enumerate().filter(|(_, text)| !text.is_empty()) {
            let mut path = tp.0.clone();
            path.extend([(at + i) as u32, j as u32, 0]);
            s.sel = Selection::caret(Pos { story, path: Path(path), off: 0 });
            s.pending = None;
            super::type_text(s, text)?;
        }
    }
    // The new rows' cells have ids to answer, as `table.insert`'s have.
    if s.stable_ids {
        s.doc.ensure_para_ids();
    }
    let mut answer = fix_caret(s, &tp, at, c)?;
    answer["rows"] = json!(n);
    Ok(answer)
}

fn col(s: &mut Session, right: bool) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
    let g = t.grid_col(r, c);
    let span = t.rows.get(r).and_then(|x| x.cells.get(c)).map(|x| x.span()).unwrap_or(1);
    if right {
        t.insert_col(g + span);
    } else {
        t.insert_col_like(g, g);
    }
    // Keep the table within its width: shrink all columns proportionally.
    let total: f32 = t.grid.iter().sum();
    let before: f32 = total - t.grid.get(if right { g + span } else { g }).copied().unwrap_or(0.0);
    if before > 0.0 {
        let k = before / total;
        t.grid.iter_mut().for_each(|w| *w *= k);
        sync_cell_widths(t);
    }
    fix_caret(s, &tp, r, if right { c + 1 } else { c })
}

fn del_row(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, _) = cell(s)?;
    let rows: std::collections::BTreeSet<usize> = selected_cells(s).into_iter().map(|x| x.0).collect();
    delete_rows(s, s.sel.focus.story, &tp, rows.into_iter())?;
    fix_caret(s, &tp, r, 0)
}

fn del_col(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let story = s.sel.focus.story;
    let t = s.doc.table_mut(story, &tp)?;
    if t.grid.len() <= 1 {
        return del_table(s, &Value::Null);
    }
    let g = t.grid_col(r, c);
    t.delete_col(g);
    // Rows left without cells are dropped; if that was every row, no table is left.
    if t.rows.is_empty() {
        return del_table(s, &Value::Null);
    }
    fix_caret(s, &tp, r, c.saturating_sub(1))
}

fn del_table(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let story = s.sel.focus.story;
    let rows = s.doc.table(story, &tp).map_or(0, |t| t.rows.len());
    delete_rows(s, story, &tp, 0..rows)?;
    s.sel = Selection::caret(s.doc.clamp(&Pos { story, path: tp, off: 0 }));
    sel_result(s)
}

fn merge(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let cells = selected_cells(s);
    if cells.len() < 2 {
        return Err(CmdError::Failed("select two or more cells to merge".into()));
    }
    let story = s.sel.focus.story;
    let (r0, r1) = (cells.iter().map(|x| x.0).min().unwrap_or(0), cells.iter().map(|x| x.0).max().unwrap_or(0));
    let t = s.doc.table_mut(story, &tp)?;
    let c0 = cells.iter().map(|x| x.1).min().unwrap_or(0);
    let c1 = cells.iter().map(|x| x.1).max().unwrap_or(0);
    let g0 = t.grid_col(r0, c0);
    let g1 = t.grid_col(r0, c1) + t.rows.get(r0).and_then(|r| r.cells.get(c1)).map(|c| c.span()).unwrap_or(1) - 1;
    t.merge(r0, r1, g0, g1);
    fix_caret(s, &tp, r0, c0)
}

fn split_table(s: &mut Session, _: &Value) -> CmdResult {
    let (tp, r, _) = cell(s)?;
    if r == 0 {
        return Err(CmdError::Failed("can't split at the first row".into()));
    }
    let story = s.sel.focus.story;
    let t = s.doc.table_mut(story, &tp)?;
    let tail_rows = t.rows.split_off(r);
    let tail = Table { id: None, props: t.props.clone(), grid: t.grid.clone(), rows: tail_rows, wrap: t.wrap.clone() };
    let after = tp.with_last(tp.last() + 1);
    s.doc.insert_block(story, &after, Block::Para(Paragraph::new()))?;
    s.doc.insert_block(story, &after.with_last(after.last() + 1), Block::Table(tail))?;
    s.sel = Selection::caret(Pos { story, path: after, off: 0 });
    sel_result(s)
}

/// The sides of the cell at (`r`, `c`) a Borders button `kind` sets, in the block of cells rows
/// `r0..=r1`, cells `c0..=c1`: [top, left, bottom, right].
fn border_sides(kind: &str, (r, c): (usize, usize), (r0, r1): (usize, usize), (c0, c1): (usize, usize)) -> [bool; 4] {
    match kind {
        "all" | "none" => [true; 4],
        "outside" => [r == r0, c == c0, r == r1, c == c1],
        "inside" => [r > r0, c > c0, r < r1, c < c1],
        "top" => [r == r0, false, false, false],
        "bottom" => [false, false, r == r1, false],
        "left" => [false, c == c0, false, false],
        "right" => [false, false, false, c == c1],
        _ => [false; 4],
    }
}

/// Table Design › Borders, on the selected cells: with the whole table
/// selected (or only a caret in it) the table's borders, each cell's own border on those sides
/// cleared so the table's shows; with some cells selected, the edges of that block of cells
/// (and the matching edges of the cells next to it).
fn borders(s: &mut Session, v: &Value) -> CmdResult {
    let kind = p::str(v, "kind").unwrap_or("all");
    if !matches!(kind, "all" | "outside" | "inside" | "none" | "top" | "bottom" | "left" | "right") {
        return Err(CmdError::Params(format!("table.borders: `kind` is one of all, outside, inside, none, top, bottom, left, right; got `{kind}`")));
    }
    let w = p::f32(v, "width").unwrap_or(0.5).clamp(0.25, 6.0);
    let color = p::fill(v, "color")?;
    let b = Border { style: BorderStyle::Single, width: w, color, space: 0.0, color_kept: None };
    let none = Border { style: BorderStyle::None, width: 0.0, color: None, space: 0.0, color_kept: None };
    let (tp, _, _) = cell(s)?;
    let cells = selected_cells(s);
    let (rows, widest) =
        s.doc.table(s.sel.focus.story, &tp).map(|t| (t.rows.len(), t.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0))).unwrap_or_default();
    let (r0, r1) = (cells.iter().map(|c| c.0).min().unwrap_or(0), cells.iter().map(|c| c.0).max().unwrap_or(0));
    let (c0, c1) = (cells.iter().map(|c| c.1).min().unwrap_or(0), cells.iter().map(|c| c.1).max().unwrap_or(0));
    let whole = s.sel.is_collapsed() || (r0 == 0 && r1 + 1 >= rows && c0 == 0 && c1 + 1 >= widest);
    if whole {
        return with_table(s, |t| {
            let mut cur = t.props.borders.clone().unwrap_or_default();
            let (b, none) = (Some(b.clone()), Some(none.clone()));
            match kind {
                "all" => cur = b.map(Borders::all).unwrap_or_default(),
                "none" => cur = none.map(Borders::all).unwrap_or_default(),
                "outside" => {
                    (cur.top, cur.bottom, cur.left, cur.right) = (b.clone(), b.clone(), b.clone(), b);
                    // The cleared inside sides must not fall back to the table style (Word writes nil).
                    (cur.between, cur.inside_v) = (none.clone(), none);
                }
                "inside" => {
                    (cur.between, cur.inside_v) = (b.clone(), b);
                    // The cleared outer sides must not fall back to the table style (Word writes nil).
                    (cur.top, cur.bottom, cur.left, cur.right) = (none.clone(), none.clone(), none.clone(), none);
                }
                "top" => cur.top = b,
                "bottom" => cur.bottom = b,
                "left" => cur.left = b,
                _ => cur.right = b,
            }
            t.props.borders = Some(cur);
            let last_row = t.rows.len().saturating_sub(1);
            for (r, row) in t.rows.iter_mut().enumerate() {
                let last = row.cells.len().saturating_sub(1);
                for (c, cl) in row.cells.iter_mut().enumerate() {
                    let sides = border_sides(kind, (r, c), (0, last_row), (0, last));
                    if let Some(own) = cl.props.borders.as_mut() {
                        for (on, side) in sides.into_iter().zip([&mut own.top, &mut own.left, &mut own.bottom, &mut own.right]) {
                            if on {
                                *side = None;
                            }
                        }
                    }
                }
            }
        });
    }
    let line = if kind == "none" { none } else { b };
    with_table(s, |t| {
        let mut set = |r: usize, c: usize, side: usize| {
            if let Some(cl) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) {
                let own = cl.props.borders.get_or_insert_with(Borders::default);
                let line = Some(line.clone());
                match side {
                    0 => own.top = line,
                    1 => own.left = line,
                    2 => own.bottom = line,
                    _ => own.right = line,
                }
            }
        };
        for r in r0..=r1 {
            for c in c0..=c1 {
                let sides = border_sides(kind, (r, c), (r0, r1), (c0, c1));
                for (side, on) in sides.into_iter().enumerate() {
                    if !on {
                        continue;
                    }
                    set(r, c, side);
                    // The cell on the other side of an edge of the block gets the same edge.
                    match side {
                        0 if r == r0 && r > 0 => set(r - 1, c, 2),
                        1 if c == c0 && c > 0 => set(r, c - 1, 3),
                        2 if r == r1 => set(r + 1, c, 0),
                        3 if c == c1 => set(r, c + 1, 1),
                        _ => {}
                    }
                }
            }
        }
    })
}

fn cell_text(c: &kition_doc_doc::Cell) -> String {
    c.blocks.iter().filter_map(|b| b.as_para().map(|p| p.plain_text())).collect::<Vec<_>>().join("\n")
}

fn sort_table(s: &mut Session, v: &Value) -> CmdResult {
    let col = p::u64(v, "column").unwrap_or(0) as usize;
    let desc = p::bool(v, "descending").unwrap_or(false);
    let header = p::bool(v, "header");
    with_table(s, |t| {
        let skip = usize::from(header.unwrap_or(t.rows.first().is_some_and(|r| r.props.header)));
        let Some(body) = t.rows.get_mut(skip..) else { return };
        body.sort_by(|a, b| {
            let ka = a.cells.get(col).map(cell_text).unwrap_or_default();
            let kb = b.cells.get(col).map(cell_text).unwrap_or_default();
            let o = match (ka.trim().replace(',', "").parse::<f64>(), kb.trim().replace(',', "").parse::<f64>()) {
                (Ok(x), Ok(y)) => x.total_cmp(&y),
                _ => ka.to_lowercase().cmp(&kb.to_lowercase()),
            };
            if desc { o.reverse() } else { o }
        });
    })
}

/// The paragraphs a table becomes as text, made of what its cells hold: the words with their
/// formatting, the pictures, the fields and the rest. A paragraph is of the kind the first one in
/// it was.
#[derive(Default)]
struct TextLines {
    done: Vec<Paragraph>,
    line: Option<Paragraph>,
}

impl TextLines {
    fn add(&mut self, p: &Paragraph) {
        let mut p = p.clone();
        match &mut self.line {
            Some(line) => {
                line.mark = std::mem::take(&mut p.mark);
                line.append(p);
            }
            None => {
                // A content control around the cell's paragraphs is not around the other cells.
                (p.wrap, p.props.control) = (Vec::new(), None);
                p.touch();
                self.line = Some(p);
            }
        }
    }

    fn end_line(&mut self) {
        self.done.push(self.line.take().unwrap_or_default());
    }

    /// After a cell that another follows: `sep`, as the end of the cell looks, or a new line.
    fn separate(&mut self, sep: &str) -> Result<(), CmdError> {
        if sep == "\n" {
            self.end_line();
            return Ok(());
        }
        let line = self.line.get_or_insert_default();
        line.mark = line.mark.formatting();
        line.insert_text(line.len(), sep, &line.mark.clone())?;
        Ok(())
    }
}

/// Convert nested tables in place among the cell's paragraphs, using the same separator at every level.
fn table_text(table: &Table, sep: &str, depth: usize, out: &mut TextLines) -> Result<(), CmdError> {
    if depth >= kition_doc_doc::MAX_TABLE_DEPTH {
        return Err(CmdError::Failed("The tables are nested too deeply to convert. Convert an inner table first.".into()));
    }
    for (r, row) in table.rows.iter().enumerate() {
        if r > 0 {
            out.end_line();
        }
        for (c, cell) in row.cells.iter().enumerate() {
            if c > 0 {
                out.separate(sep)?;
            }
            for (i, block) in cell.blocks.iter().enumerate() {
                if i > 0 {
                    out.end_line();
                }
                match &**block {
                    Block::Para(p) => out.add(p),
                    Block::Table(inner) => table_text(inner, sep, depth + 1, out)?,
                }
            }
        }
    }
    Ok(())
}

fn to_text(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, _, _) = cell(s)?;
    let sep = match p::str(v, "separator").unwrap_or("tab") {
        "comma" => ",",
        "paragraph" => "\n",
        "tab" => "\t",
        other => return Err(CmdError::Params(format!("table.toText: `separator` is one of tab, comma, paragraph; got `{other}`"))),
    };
    let story = s.sel.focus.story;
    let t = s.doc.table(story, &tp).ok_or_else(|| CmdError::Failed("no table".into()))?;
    let mut text = TextLines::default();
    table_text(t, sep, 0, &mut text)?;
    text.end_line();
    s.doc.remove_block(story, &tp)?;
    for (i, line) in text.done.into_iter().enumerate() {
        s.doc.insert_block(story, &tp.with_last(tp.last() + i), Block::Para(line))?;
    }
    s.sel = Selection::caret(Pos { story, path: tp, off: 0 });
    sel_result(s)
}

/// Table Layout › Formula: a `=` field computed from the table (see [`super::table_formula`]):
/// arithmetic, cell references and ranges, ABOVE/BELOW/LEFT/RIGHT, Word's functions and a `\#`
/// number picture. A formula that cannot be computed is an error and nothing is inserted.
fn formula(s: &mut Session, v: &Value) -> CmdResult {
    let (tp, r, c) = cell(s)?;
    let code = p::str(v, "formula").unwrap_or("=SUM(ABOVE)").trim();
    let instr = if code.starts_with('=') { code.to_owned() } else { format!("={code}") };
    let t = s.doc.table(s.sel.focus.story, &tp).cloned().ok_or_else(|| CmdError::Failed("no table".into()))?;
    let text = super::table_formula::evaluate(&instr, &t, r, c).map_err(|e| CmdError::Params(format!("{instr}: {e}")))?;
    let props = s.typing_props();
    let at = super::delete_selection(s)?;
    let end = s.doc.insert_object(
        &at,
        kition_doc_doc::InlineObject::Field { instr, result: text.clone(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
        &props,
    )?;
    s.sel = Selection::caret(end);
    Ok(json!({"result": text}))
}

fn select_cells(s: &mut Session, tp: &Path, which: Option<(usize, Option<usize>)>) -> CmdResult {
    let story = s.sel.focus.story;
    let Some(t) = s.doc.table(story, tp) else { return sel_result(s) };
    let (r0, r1, c0, c1) = match which {
        None => (0, t.rows.len().saturating_sub(1), 0, usize::MAX),
        Some((r, None)) => (r, r, 0, usize::MAX),
        Some((r, Some(c))) => (r, r, c, c),
    };
    let last_c = t.rows.get(r1).map(|x| x.cells.len().saturating_sub(1)).unwrap_or(0).min(c1);
    let mut a = tp.0.clone();
    a.extend([r0 as u32, c0 as u32, 0]);
    let mut b = tp.0.clone();
    b.extend([r1 as u32, last_c as u32]);
    let end_path = s.doc.para_paths(story).into_iter().rfind(|q| q.0.starts_with(&b)).unwrap_or_else(|| {
        let mut x = b.clone();
        x.push(0);
        Path(x)
    });
    let off = s.doc.para(story, &end_path).map(|x| x.len()).unwrap_or(0);
    s.sel = Selection { anchor: Pos { story, path: Path(a), off: 0 }, focus: Pos { story, path: end_path, off } };
    sel_result(s)
}

fn from_text(s: &mut Session, v: &Value) -> CmdResult {
    let sep = if p::str(v, "separator") == Some("comma") { ',' } else { '\t' };
    let (a, b) = s.sel.ordered();
    if a.path.parent() != b.path.parent() || a.story != b.story {
        return Err(CmdError::Failed("select paragraphs to convert".into()));
    }
    let lines: Vec<String> =
        (a.path.last()..=b.path.last()).filter_map(|i| s.doc.para(a.story, &a.path.with_last(i)).map(|p| p.plain_text())).collect();
    let cols = lines.iter().map(|l| l.split(sep).count()).max().unwrap_or(1).max(1);
    if cols > MAX_COLS || lines.len() > MAX_ROWS {
        return Err(CmdError::Failed(format!(
            "the text makes a table of {} rows and {cols} columns; a table has at most {MAX_ROWS} rows and {MAX_COLS} columns, so nothing was converted: select fewer paragraphs, or separate them into fewer columns",
            lines.len()
        )));
    }
    let width = super::page::sect(s).text_width();
    let mut t = Table::new(lines.len().max(1), cols, width);
    for (r, l) in lines.iter().enumerate() {
        for (c, txt) in l.split(sep).enumerate() {
            if let Some(cl) = t.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) {
                cl.blocks = vec![para_block(Paragraph::with_text(txt.trim(), Default::default()))];
            }
        }
    }
    for i in (a.path.last()..=b.path.last()).rev() {
        s.doc.remove_block(a.story, &a.path.with_last(i))?;
    }
    s.doc.insert_block(a.story, &a.path, Block::Table(t))?;
    let mut first = a.path.0.clone();
    first.extend([0, 0, 0]);
    s.sel = Selection::caret(Pos { story: a.story, path: Path(first), off: 0 });
    sel_result(s)
}

fn quick_table(s: &mut Session, v: &Value) -> CmdResult {
    let kind = p::str(v, "kind").unwrap_or("tabular");
    let data: Vec<Vec<&str>> = match kind {
        "calendar" => {
            let mut rows = vec![vec!["M", "T", "W", "T", "F", "S", "S"]];
            let days = [
                "", "", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22",
                "23", "24", "25", "26", "27", "28", "29", "30", "31", "", "", "",
            ];
            for ch in days.chunks(7) {
                rows.push(ch.to_vec());
            }
            rows
        }
        "matrix" => vec![
            vec!["", "Column A", "Column B", "Column C"],
            vec!["Row 1", "1", "2", "3"],
            vec!["Row 2", "4", "5", "6"],
            vec!["Row 3", "7", "8", "9"],
        ],
        _ => vec![
            vec!["Item", "Needed"],
            vec!["Books", "1"],
            vec!["Magazines", "3"],
            vec!["Notebooks", "1"],
            vec!["Paper pads", "1"],
            vec!["Pens", "3"],
            vec!["Pencils", "2"],
        ],
    };
    let cols = data.iter().map(Vec::len).max().unwrap_or(1);
    let width = super::page::sect(s).text_width();
    let mut t = Table::new(data.len(), cols, width);
    t.props.style = Some(if kind == "calendar" { "GridTable1Light" } else { "GridTable4AccentBlue" }.into());
    for (r, row) in data.iter().enumerate() {
        for (c, txt) in row.iter().enumerate() {
            if let Some(cl) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
                cl.blocks = vec![para_block(Paragraph::with_text(txt, Default::default()))];
            }
        }
    }
    if let Some(r) = t.rows.first_mut() {
        r.props.header = true;
    }
    let story = s.sel.focus.story;
    let at = super::delete_selection(s)?;
    let new = s.doc.split_paragraph(&at)?;
    s.doc.insert_block(story, &new.path, Block::Table(t))?;
    let mut first = new.path.0.clone();
    first.extend([0, 0, 0]);
    s.sel = Selection::caret(Pos { story, path: Path(first), off: 0 });
    let _ = StoryRef::Body;
    sel_result(s)
}
