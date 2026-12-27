//! Table Design › Table Styles: create, modify and delete table styles (whole table, header and
//! total rows, first and last columns, banded rows and columns), stored as table styles in the
//! document's style sheet (ECMA-376 §17.7.6).

use std::sync::Arc;

use kition_doc_doc::Color;
use kition_doc_doc::props::{Border, BorderStyle, Borders, CharProps, ParaProps};
use kition_doc_doc::styles::{Style, StyleKind, StyleSheet, TableStyleParts, TableStyleProps};
use kition_doc_doc::{Block, Table};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// The regions a table style formats, by param name: the table style options they follow.
pub const REGIONS: [&str; 7] = ["wholeTable", "headerRow", "lastRow", "firstColumn", "lastColumn", "bandedRows", "bandedColumns"];

/// The formatting params both commands share; each region (`wholeTable`, `headerRow`, `lastRow`
/// (the total row), `firstColumn`, `lastColumn`, `bandedRows`, `bandedColumns`) takes the same
/// shortcuts.
macro_rules! style_params {
    ($head:literal) => {
        concat!(
            "{",
            $head,
            r#", "basedOn"?: string, "wholeTable"?: Region, "headerRow"?: Region, "lastRow"?: Region (total row), "firstColumn"?: Region, "lastColumn"?: Region, "bandedRows"?: Region, "bandedColumns"?: Region, "bandSize"?: n (rows per band), "paragraph"?: ParaProps, "apply"?: bool}"#,
            r##" where Region = {"borders"?: bool | null (true: single lines, false: none, null: inherit), "borderColor"?: Color, "borderWidth"?: pt, "fill"?: Color | null, "bold"?: bool, "italic"?: bool, "color"?: Color | null, "fontSize"?: pt, "fontFamily"?: string}, Color = "RRGGBB" | {"rgb": "#RRGGBB"} | {"theme": "accent1", "mods"?: [["lumMod", 0.75]]}"##
        )
    };
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("table.newStyle", "New Table Style", "Table Design › Table Styles", new_style).params(style_params!(r#""name": string"#)),
        CommandSpec::new("table.setStyle", "Modify Table Style", "Table Design › Table Styles", modify_style)
            .params(style_params!(r#""style"?: string (default: the current table's), "name"?: string"#)),
        CommandSpec::new("table.deleteStyle", "Delete Table Style", "Table Design › Table Styles", delete_style)
            .params(r#"{"style"?: string (default: the current table's)}"#),
    ]
}

/// A table style's id by id or display name (case-insensitive); styles of other kinds don't count.
pub fn table_style_id(s: &Session, name: &str) -> Option<String> {
    let st = &s.doc.styles.styles;
    st.iter()
        .find(|x| x.kind == StyleKind::Table && x.id == name)
        .or_else(|| st.iter().find(|x| x.kind == StyleKind::Table && x.name.eq_ignore_ascii_case(name)))
        .map(|x| x.id.clone())
}

/// The refusal of a table style the document has not: what it has is read with `style.manage`.
pub(crate) fn no_table_style(name: &str) -> CmdError {
    CmdError::Params(format!("no table style `{name}`; style.manage lists the document's styles by id and name, a table style with `kind` \"table\""))
}

/// The style of the table at the caret.
fn current_table_style(s: &Session) -> Option<String> {
    let (tp, _, _) = s.sel.focus.path.cell()?;
    s.doc.table(s.sel.focus.story, &tp)?.props.style.clone()
}

/// The style `table.newStyle` would add for `v`, validated.
fn build_new(s: &Session, v: &Value) -> Result<Style, CmdError> {
    let name = p::req_str(v, "name")?.trim().to_string();
    if name.is_empty() {
        return Err(CmdError::Params("table.newStyle: `name` is the new table style's name, such as \"Price List\"; got an empty one".into()));
    }
    if s.doc.styles.find(&name).is_some() {
        return Err(CmdError::Failed(format!("a style named `{name}` already exists")));
    }
    let based_on = match p::str(v, "basedOn") {
        Some(b) => Some(table_style_id(s, b).ok_or_else(|| no_table_style(b))?),
        None => table_style_id(s, "TableGrid").or_else(|| table_style_id(s, "TableNormal")),
    };
    let id = s.doc.styles.new_id(&name);
    let mut st = Style { id, name, kind: StyleKind::Table, based_on, priority: Some(99), ..Default::default() };
    edit(&mut st, v, &s.doc.styles)?;
    Ok(st)
}

fn new_style(s: &mut Session, v: &Value) -> CmdResult {
    let st = build_new(s, v)?;
    let id = st.id.clone();
    s.doc.styles.upsert(st);
    s.dirty = true;
    if p::bool(v, "apply").unwrap_or(true) {
        apply(s, &id)?;
    }
    Ok(json!({"id": id}))
}

/// The table style `v` names (`style`), else the current table's.
fn target(s: &Session, v: &Value) -> Result<String, CmdError> {
    match p::str(v, "style") {
        Some(n) => table_style_id(s, n).ok_or_else(|| no_table_style(n)),
        None => current_table_style(s).ok_or_else(|| CmdError::Disabled("the cursor isn't in a table with a style".into())),
    }
}

fn modify_style(s: &mut Session, v: &Value) -> CmdResult {
    let st = build_modified(s, v)?;
    let id = st.id.clone();
    s.doc.styles.upsert(st);
    s.dirty = true;
    if p::bool(v, "apply").unwrap_or(false) {
        apply(s, &id)?;
    }
    Ok(json!({"id": id}))
}

/// The style `table.setStyle` would store for `v`, validated.
fn build_modified(s: &Session, v: &Value) -> Result<Style, CmdError> {
    let id = target(s, v)?;
    let rename = p::str(v, "name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    if let Some(n) = &rename
        && s.doc.styles.find(n).is_some_and(|x| x.id != id)
    {
        return Err(CmdError::Failed(format!("a style named `{n}` already exists")));
    }
    let based_on = match p::str(v, "basedOn") {
        Some(b) => {
            let b = table_style_id(s, b).ok_or_else(|| no_table_style(b))?;
            // A style can't be based on itself or on a style based on it.
            if s.doc.styles.chain(&b).iter().any(|x| x.id == id) {
                return Err(CmdError::Params("a style can't be based on itself".into()));
            }
            Some(b)
        }
        None => None,
    };
    let mut st = s.doc.styles.get(&id).cloned().ok_or_else(|| no_table_style(&id))?;
    if let Some(n) = rename {
        st.name = n;
    }
    if let Some(b) = based_on {
        st.based_on = Some(b);
    }
    edit(&mut st, v, &s.doc.styles)?;
    Ok(st)
}

/// How table style `v["style"]` (or, without it, a new style) would look with the formatting
/// params of `table.setStyle` / `table.newStyle` applied, for a dialog's live preview. Names
/// aren't checked; `None` when the params don't validate.
pub fn preview(s: &Session, v: &Value) -> Option<TableStyleProps> {
    if !v.is_object() {
        return None;
    }
    let mut v = v.clone();
    let st = if p::str(&v, "style").is_some() {
        if let Some(o) = v.as_object_mut() {
            o.remove("name");
        }
        build_modified(s, &v).ok()?
    } else {
        // A name no style has: the look doesn't depend on it.
        v["name"] = json!("\u{1}preview");
        build_new(s, &v).ok()?
    };
    let id = st.id.clone();
    let mut sheet = s.doc.styles.clone();
    sheet.upsert(st);
    sheet.table_style(&id)
}

/// Delete a custom table style. Styles based on it are re-based on its own base with its
/// formatting folded in, so they look the same; tables using it take Table Grid (the style new
/// tables get), or no style when the document has no Table Grid.
fn delete_style(s: &mut Session, v: &Value) -> CmdResult {
    let id = target(s, v)?;
    delete(s, &id)
}

/// Delete table style `id` (also what `style.delete` runs for a table style): see
/// [`delete_style`].
pub fn delete(s: &mut Session, id: &str) -> CmdResult {
    let id = id.to_string();
    let st = s.doc.styles.get(&id).cloned().ok_or_else(|| no_table_style(&id))?;
    if st.kind != StyleKind::Table {
        return Err(CmdError::Params(format!("`{}` isn't a table style", st.name)));
    }
    if is_builtin_table_style(&st) {
        return Err(CmdError::Failed(format!("`{}` is a built-in table style and can't be deleted", st.name)));
    }
    let mut rebased = Vec::new();
    for child in s.doc.styles.styles.iter_mut().filter(|c| c.based_on.as_deref() == Some(id.as_str())) {
        let mut para = st.para.clone();
        para.overlay(&child.para);
        child.para = para;
        let mut chr = st.chr.clone();
        chr.overlay(&child.chr);
        child.chr = chr;
        if child.kind == StyleKind::Table {
            let mut parts = st.table.clone().unwrap_or_default();
            if let Some(t) = &child.table {
                parts.overlay(t);
            }
            child.table = (parts != TableStyleParts::default()).then_some(parts);
        }
        child.based_on = st.based_on.clone();
        rebased.push(child.id.clone());
    }
    s.doc.styles.styles.retain(|x| x.id != id);
    let fallback = table_style_id(s, "TableGrid");
    let mut tables = restyle(&mut s.doc.body, &id, fallback.as_deref(), 0);
    for part in s.doc.parts.values_mut() {
        tables += restyle(&mut part.blocks, &id, fallback.as_deref(), 0);
    }
    s.dirty = true;
    Ok(json!({"deleted": id, "tables": tables, "rebased": rebased}))
}

/// Whether `st` is one of Word's built-in table styles. A .docx can mark any style custom
/// (`w:customStyle`), so Table Grid and Normal Table are recognised by id and name too: deleting
/// them would leave new tables (and the fallback for deleted styles) without a style to take.
pub fn is_builtin_table_style(st: &Style) -> bool {
    const IDS: [&str; 2] = ["TableGrid", "TableNormal"];
    const NAMES: [&str; 3] = ["Table Grid", "Normal Table", "Table Normal"];
    st.builtin || IDS.iter().any(|x| st.id.eq_ignore_ascii_case(x)) || NAMES.iter().any(|x| st.name.eq_ignore_ascii_case(x))
}

/// Tables nest at most this deep for restyling.
const MAX_DEPTH: usize = 32;

/// Whether table `t`, or one nested in it, uses style `id`.
fn uses_style(t: &Table, id: &str, depth: usize) -> bool {
    t.props.style.as_deref() == Some(id)
        || (depth < MAX_DEPTH
            && t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.blocks).any(|b| b.as_table().is_some_and(|t| uses_style(t, id, depth + 1))))
}

/// Give every table in `blocks` that uses style `from` style `to`; the number restyled.
fn restyle(blocks: &mut [Arc<Block>], from: &str, to: Option<&str>, depth: usize) -> usize {
    let mut n = 0;
    for b in blocks {
        if !b.as_table().is_some_and(|t| uses_style(t, from, depth)) {
            continue;
        }
        if let Block::Table(t) = Arc::make_mut(b) {
            if t.props.style.as_deref() == Some(from) {
                t.props.style = to.map(str::to_string);
                n += 1;
            }
            if depth < MAX_DEPTH {
                for c in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                    n += restyle(&mut c.blocks, from, to, depth + 1);
                }
            }
        }
    }
    n
}

/// Apply style `id` to the table at the caret, if any.
fn apply(s: &mut Session, id: &str) -> Result<(), CmdError> {
    let Some((tp, _, _)) = s.sel.focus.path.cell() else { return Ok(()) };
    s.doc.table_mut(s.sel.focus.story, &tp)?.props.style = Some(id.to_string());
    super::table::touch_cells(s, &tp)
}

/// Apply the formatting params to `st`.
fn edit(st: &mut Style, v: &Value, styles: &StyleSheet) -> Result<(), CmdError> {
    let mut parts = st.table.take().unwrap_or_default();
    if let Some(r) = v.get("wholeTable") {
        region(r, &mut parts.fill, &mut st.chr, &mut parts.borders)?;
    }
    if let Some(r) = v.get("headerRow") {
        region(r, &mut parts.header_fill, &mut parts.header_chr, &mut parts.header_borders)?;
    }
    if let Some(r) = v.get("bandedRows") {
        region(r, &mut parts.band_fill, &mut parts.band_chr, &mut parts.band_borders)?;
    }
    if let Some(r) = v.get("lastRow") {
        region(r, &mut parts.total_fill, &mut parts.total_chr, &mut parts.total_borders)?;
    }
    if let Some(r) = v.get("firstColumn") {
        region(r, &mut parts.first_col_fill, &mut parts.first_col_chr, &mut parts.first_col_borders)?;
    }
    if let Some(r) = v.get("lastColumn") {
        region(r, &mut parts.last_col_fill, &mut parts.last_col_chr, &mut parts.last_col_borders)?;
    }
    if let Some(r) = v.get("bandedColumns") {
        region(r, &mut parts.col_band_fill, &mut parts.col_band_chr, &mut parts.col_band_borders)?;
    }
    // A fill set here drops what the file kept beside the one it replaces.
    for (region, fill) in [
        ("headerRow", "headerFill"),
        ("bandedRows", "bandFill"),
        ("lastRow", "totalFill"),
        ("firstColumn", "firstColFill"),
        ("lastColumn", "lastColFill"),
        ("bandedColumns", "colBandFill"),
    ] {
        if v.get(region).is_some_and(|r| r.get("fill").is_some()) {
            parts.fills_kept.remove(fill);
        }
    }
    if let Some(n) = v.get("bandSize") {
        parts.band_size = match n {
            Value::Null => None,
            n => Some(
                n.as_u64()
                    .ok_or_else(|| CmdError::Params(format!("`bandSize` is a whole number of rows or columns (1 to 1000); got {n}")))?
                    .clamp(1, 1000) as u32,
            ),
        };
    }
    if v.get("para").is_some() {
        return Err(CmdError::Params("`para` is `paragraph`, as a style stores it".into()));
    }
    if let Some(pp) = v.get("paragraph") {
        p::para_names(pp, "paragraph")?;
    }
    if let Some(pp) = p::props::<ParaProps>(v, "paragraph", crate::cmd::para::PARA_TAKES)? {
        crate::cmd::para::overlay_style(&mut st.para, &pp, st.based_on.clone(), styles);
        st.para.style = None;
        st.para.numbering = None;
    }
    st.table = (parts != TableStyleParts::default()).then_some(parts);
    Ok(())
}

/// The members a region takes.
const REGION_KEYS: [&str; 9] = ["borders", "borderColor", "borderWidth", "fill", "bold", "italic", "color", "fontSize", "fontFamily"];

/// One region's shortcuts: borders, fill and character formatting.
fn region(r: &Value, fill: &mut Option<Color>, chr: &mut CharProps, borders: &mut Option<Borders>) -> Result<(), CmdError> {
    let Some(given) = r.as_object() else {
        return Err(CmdError::Params(format!(
            "a region is an object of {}, such as {{\"fill\": {{\"rgb\": \"#DDEBF7\"}}, \"bold\": true}}; got {r}",
            REGION_KEYS.join(", ")
        )));
    };
    if let Some(key) = given.keys().find(|k| !REGION_KEYS.contains(&k.as_str())) {
        return Err(CmdError::Params(format!("a region has no `{key}`: its members are {}", REGION_KEYS.join(", "))));
    }
    let color = |k: &str| -> Result<Option<Color>, CmdError> { Ok(p::color(r, k)?.filter(|c| !c.is_auto())) };
    if r.get("fill").is_some() {
        *fill = color("fill")?;
    }
    if r.get("color").is_some() {
        chr.color = p::color(r, "color")?;
        chr.color_kept = None;
    }
    if let Some(b) = p::bool(r, "bold") {
        chr.bold = Some(b);
        chr.bold_cs = Some(b);
    }
    if let Some(b) = p::bool(r, "italic") {
        chr.italic = Some(b);
        chr.italic_cs = Some(b);
    }
    if let Some(sz) = p::f32(r, "fontSize") {
        chr.size = Some(sz.clamp(1.0, 1638.0));
        chr.size_cs = chr.size;
    }
    if let Some(f) = p::str(r, "fontFamily").map(str::trim).filter(|f| !f.is_empty()) {
        chr.font = Some(f.to_string());
    }
    match r.get("borders") {
        Some(Value::Bool(true)) => {
            let width = p::f32(r, "borderWidth").unwrap_or(0.5).clamp(0.25, 6.0);
            *borders = Some(Borders::all(Border { style: BorderStyle::Single, width, color: color("borderColor")?, space: 0.0, color_kept: None }));
        }
        Some(Value::Bool(false)) => {
            *borders = Some(Borders::all(Border { style: BorderStyle::None, width: 0.0, color: None, space: 0.0, color_kept: None }))
        }
        Some(Value::Null) => *borders = None,
        Some(_) => return Err(CmdError::Params("`borders` is true, false or null".into())),
        None => {}
    }
    Ok(())
}
