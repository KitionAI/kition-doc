//! Insert tab: pages, tables, pictures, shapes, links, bookmarks, headers/footers, text, symbols.

use kition_doc_doc::drawing::{DrawingKind, Fill, Geom};
use kition_doc_doc::para::{Float, InlineObject, Wrap};
use kition_doc_doc::props::{Align, CharProps, Rgb, TabAlign, TabStop};
use kition_doc_doc::table::MAX_COLS;
use kition_doc_doc::{Block, Paragraph, PartKind, Path, Pos, StoryRef, Table, para_block};
use serde_json::{Value, json};

use super::{delete_selection, sel_result, split_para, type_text};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("page.insertBreak", "Page Break", "Insert › Pages", |s, _| {
            type_text(s, "\u{000C}")?;
            sel_result(s)
        }),
        CommandSpec::new("page.insertBlank", "Blank Page", "Insert › Pages", |s, _| {
            type_text(s, "\u{000C}")?;
            let at = s.sel.focus.clone();
            let at = split_para(s, &at)?;
            s.doc.insert_text(&at, "\u{000C}", &CharProps::default())?;
            s.sel = Selection::caret(at);
            sel_result(s)
        }),
        CommandSpec::new("page.insertCover", "Cover Page", "Insert › Pages", cover_page).params(r#"{"title"?: string, "subtitle"?: string, "author"?: string, "date"?: string}"#),
        CommandSpec::new("table.insert", "Table", "Insert › Tables", table).params(r#"{"rows"?: n, "columns"?: n, "style"?: string, "cells"?: [[string]]}"#),
        CommandSpec::new("image.insert", "Pictures", "Insert › Illustrations", picture).params(r#"{"path"?: string, "data"?: base64, "width"?: pt, "altText"?: string}"#),
        CommandSpec::new("shape.insert", "Shapes", "Insert › Illustrations", shape)
            .params(r##"{"kind"?: "rectangle|roundedRectangle|ellipse|triangle|diamond|line|arrow|star|heart|textBox", "preset"?: DrawingML preset name, "width"?: pt, "height"?: pt, "fill"?: {"rgb": "#RRGGBB"} | {"theme": "accent1"}, "stroke"?: {"rgb": "#RRGGBB"} | {"theme": "accent1"}}"##),
        CommandSpec::new("textBox.insert", "Text Box", "Insert › Text", text_box)
            .params(r#"{"text"?: string, "width"?: pt, "height"?: pt}"#)
            .when(|s| {
                // No text box inside a text box.
                matches!(s.sel.focus.story, StoryRef::Part(id) if s.doc.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox))
                    .then_some("text boxes can't go inside a text box")
            }),
        CommandSpec::new("link.insert", "Link", "Insert › Links", link).key("Mod+K").params(r#"{"url": string, "text"?: string}"#),
        CommandSpec::new("link.remove", "Remove Hyperlink", "Insert › Links", |s, _| super::format::apply(s, &|c| {
            c.link = None;
            if c.style.as_deref() == Some("Hyperlink") {
                c.style = None;
            }
        })),
        CommandSpec::new("bookmark.insert", "Bookmark", "Insert › Links", bookmark).params(r#"{"name": string}"#),
        CommandSpec::new("header.insert", "Header", "Insert › Header & Footer", |s, v| header_footer(s, v, true)).params(r#"{"text"?: string, "preset"?: "blank|blankThree|title"}"#),
        CommandSpec::new("footer.insert", "Footer", "Insert › Header & Footer", |s, v| header_footer(s, v, false)).params(r#"{"text"?: string, "preset"?: "blank|blankThree|pageNumber"}"#),
        CommandSpec::new("pageNumber.insert", "Page Number", "Insert › Header & Footer", page_number).params(r#"{"position"?: "top|bottom|current", "align"?: "left|center|right", "format"?: "x of y"}"#),
        CommandSpec::new("header.edit", "Edit Header", "Insert › Header & Footer › Header", |s, _| edit_hf(s, true)),
        CommandSpec::new("footer.edit", "Edit Footer", "Insert › Header & Footer › Footer", |s, _| edit_hf(s, false)),
        // Back to where the caret was in the body (a note's reference, for a note).
        CommandSpec::new("header.close", "Close Header and Footer", "Header & Footer", |s, _| {
            if s.sel.focus.story != StoryRef::Body {
                let back = s.body_return.clone().filter(|p| p.story == StoryRef::Body).map(|p| s.doc.clamp(&p));
                s.sel = Selection::caret(back.unwrap_or_else(|| s.doc.start_of(StoryRef::Body)));
            }
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("header.remove", "Remove Header", "Insert › Header & Footer › Header", |s, _| {
            s.doc.last_section.headers = Default::default();
            for path in s.doc.para_paths(StoryRef::Body) {
                if s.doc.para(StoryRef::Body, &path).is_some_and(|p| p.section.is_some())
                    && let Ok(p) = s.doc.para_mut(StoryRef::Body, &path)
                    && let Some(sec) = p.section.as_mut()
                {
                    sec.headers = Default::default();
                }
            }
            sel_result(s)
        }),
        CommandSpec::new("footer.remove", "Remove Footer", "Insert › Header & Footer › Footer", |s, _| {
            s.doc.last_section.footers = Default::default();
            sel_result(s)
        }),
        CommandSpec::new("field.insertDateTime", "Date & Time", "Insert › Text", date_time).params(r#"{"format"?: "M/d/yyyy", "update"?: bool}"#),
        CommandSpec::new("symbol.insert", "Symbol", "Insert › Symbols", symbol).params(r#"{"char": string, "fontFamily"?: string (the symbol's own font family)}"#),
        CommandSpec::new("field.insert", "Field", "Insert › Text › Quick Parts", field).key("Mod+F9").params(r#"{"code": string (the field code), "result"?: string}"#),
        CommandSpec::new("dropCap.set", "Drop Cap", "Insert › Text", |s, v| {
            let lines = p::u64(v, "lines").unwrap_or(3).min(10) as u8;
            super::para::fmt(s, &|p| {
                p.drop_cap = Some(lines);
                p.plain_drop_cap();
            })
        })
        .params(r#"{"lines"?: n (0 = none)}"#),
        CommandSpec::new("horizontalLine.insert", "Horizontal Line", "Home › Paragraph › Borders", |s, _| {
            super::para::fmt(s, &|p| {
                p.borders = Some(kition_doc_doc::props::Borders { bottom: Some(kition_doc_doc::props::Border::single(1.5)), ..Default::default() })
            })
        }),
        // Art text: a floating text box without fill or outline, its text large and coloured,
        // optionally bent by a preset text warp (KitDrawing 1.3 DR26), as `drawing.insert` makes it.
        CommandSpec::new("artText.insert", "Art text", "Insert › Text", |s, v| {
            let text = p::str(v, "text").unwrap_or("Your text here").to_string();
            let runs = json!([{ "text": text, "fontSize": 36, "bold": true, "color": { "rgb": "#156082" } }]);
            let mut params = json!({
                "kind": "textBox",
                "frame": { "width": 360, "height": 72 },
                "text": { "paragraphs": [{ "align": "center", "runs": runs }] },
                "fill": { "none": true },
                "stroke": { "none": true },
            });
            if let Some(w) = v.get("warp") {
                params["warp"] = w.clone();
            }
            s.run("drawing.insert", &params)
        })
        .params(r#"{"text"?: string, "warp"?: preset (textArchUp, textWave1, textInflate…)}"#),
        CommandSpec::new("text.insertFromFile", "Text from File", "Insert › Text › Object", |s, v| {
            let path = p::req_str(v, "path")?;
            let file = crate::io::open_path_file(std::path::Path::new(path), None).map_err(CmdError::Failed)?;
            let frag = super::paste::adopt(s, file.doc)?;
            let at = delete_selection(s)?;
            let end = s.doc.insert_fragment(&at, &frag)?;
            s.sel = Selection::caret(end);
            let mut answer = sel_result(s)?;
            super::file::tell_not_read(&mut answer, &file.unread, file.flattened);
            Ok(answer)
        })
        .params(r#"{"path": string}"#),
    ]
}

/// Insert a block after the caret's paragraph (splitting it if the caret is mid-paragraph).
fn insert_block_at_caret(s: &mut Session, block: Block) -> Result<Path, CmdError> {
    let at = delete_selection(s)?;
    let len = s.doc.para_at(&at).map(|p| p.len()).unwrap_or(0);
    let insert_at = if at.off == 0 {
        at.path.clone()
    } else {
        let new = s.doc.split_paragraph(&at)?;
        if at.off >= len { at.path.with_last(at.path.last() + 1) } else { new.path }
    };
    s.doc.insert_block(at.story, &insert_at, block)?;
    // A paragraph always follows a table.
    let next = insert_at.with_last(insert_at.last() + 1);
    if s.doc.block(at.story, &next).is_none() {
        s.doc.insert_block(at.story, &next, Block::Para(Paragraph::new()))?;
    }
    // An empty paragraph we inserted before? Remove if the table took its place at the start.
    Ok(insert_at)
}

/// The row limit for a newly inserted table, including one filled from CSV.
pub(super) const MAX_INSERT_ROWS: usize = 1000;

fn table(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("cols").is_some() {
        return Err(CmdError::Params("table.insert: the number of columns is `columns`, not `cols`: {\"rows\": 2, \"columns\": 3}".into()));
    }
    let cells = table_cells(v)?;
    // Without `cells`, two by two; with them, as many as they fill.
    let given = |name: &str, filled: usize| p::u64(v, name).map_or(if cells.is_empty() { 2 } else { filled }, |n| n as usize);
    let rows = given("rows", cells.len()).clamp(1, MAX_INSERT_ROWS);
    let cols = given("columns", cells.iter().map(Vec::len).max().unwrap_or(0)).clamp(1, MAX_COLS);
    if cells.len() > rows || cells.iter().any(|row| row.len() > cols) {
        return Err(CmdError::Params(format!(
            "table.insert: `cells` has more rows or columns than `rows` ({rows}) and `columns` ({cols}); leave them out to fit the cells"
        )));
    }
    let width = s.doc.sections().first().map(|(_, sp)| sp.text_width()).unwrap_or(468.0);
    let mut t = Table::new(rows, cols, width);
    for (row, texts) in t.rows.iter_mut().zip(&cells) {
        for (cell, text) in row.cells.iter_mut().zip(texts) {
            let props = cell.blocks.first().and_then(|block| match &**block {
                Block::Para(p) => Some(p.props.clone()),
                Block::Table(_) => None,
            });
            let mut para = Paragraph::with_text(text, CharProps::default());
            para.props = props.unwrap_or_default();
            cell.blocks = vec![para_block(para)];
        }
    }
    if let Some(st) = p::str(v, "style") {
        t.props.style = Some(super::table_style::table_style_id(s, st).ok_or_else(|| super::table_style::no_table_style(st))?);
    }
    let story = s.sel.focus.story;
    let path = insert_block_at_caret(s, Block::Table(t))?;
    let mut first = path.0.clone();
    first.extend([0, 0, 0]);
    s.sel = Selection::caret(Pos { story, path: Path(first), off: 0 });
    // The new table's id (`table:…`, as queries and `set` name it): a session that keeps tool
    // ids numbers the new table and rows now, as it would after the command.
    if s.stable_ids {
        s.doc.ensure_para_ids();
    }
    let id = s.doc.table(story, &path).and_then(|t| t.id).map(kition_doc_doc::ids::table);
    let mut answer = json!({"table": path.0});
    if let Some(id) = id {
        answer["id"] = json!(id);
    }
    Ok(answer)
}

/// `table.insert`'s `cells`: the text of each cell, by row (none when not given).
fn table_cells(v: &Value) -> Result<Vec<Vec<String>>, CmdError> {
    let form = r#"`cells` is the text of each cell by row, such as [["Region", "Sales"], ["North", "1.2M"]]"#;
    let Some(rows) = v.get("cells").filter(|cells| !cells.is_null()) else { return Ok(Vec::new()) };
    let rows = rows.as_array().ok_or_else(|| CmdError::Params(format!("table.insert: {form}; got {rows}")))?;
    rows.iter()
        .map(|row| {
            let row = row.as_array().ok_or_else(|| CmdError::Params(format!("table.insert: {form}; a row is {row}")))?;
            row.iter()
                .map(|text| match text.as_str() {
                    Some(text) if text.contains(['\n', '\r']) => Err(CmdError::Params(format!(
                        "table.insert: a cell's text holds a line break ({text:?}); give each cell one paragraph of text"
                    ))),
                    Some(text) => super::check_text(text, false).map(|()| text.to_owned()),
                    None => Err(CmdError::Params(format!("table.insert: {form}; a cell is {text}"))),
                })
                .collect()
        })
        .collect()
}

/// Minimal base64 (standard alphabet, padding optional, whitespace ignored).
/// Why `data` of `command` is refused: not base64. Says what it got (its length and start) and
/// how to write it.
pub fn not_base64(command: &str, data: &str) -> CmdError {
    let start: String = data.chars().take(12).collect();
    CmdError::Params(format!(
        "{command}: `data` is not base64 (got {} characters starting `{start}`); give the file's bytes in standard base64, such as \"iVBORw0KGgoAAAANSUhEUg...\" for a PNG",
        data.chars().count()
    ))
}

pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut buf = 0u32;
    let mut n = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((buf >> n) as u8);
            buf &= (1 << n) - 1;
        }
    }
    Some(out)
}

pub fn base64_encode(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for ch in b.chunks(3) {
        let n =
            (ch.first().copied().unwrap_or(0) as u32) << 16 | (ch.get(1).copied().unwrap_or(0) as u32) << 8 | ch.get(2).copied().unwrap_or(0) as u32;
        for i in 0..4 {
            if i <= ch.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn picture(s: &mut Session, v: &Value) -> CmdResult {
    let bytes = if let Some(d) = p::str(v, "data") {
        base64_decode(d).ok_or_else(|| not_base64("image.insert", d))?
    } else if let Some(path) = p::str(v, "path") {
        // Through the host in a hosted session, by its path in the workspace (KHP A29).
        crate::disk::read_lent(path).map_err(CmdError::Failed)?
    } else {
        s.ui_requests.push(json!({"open": "insertPicture"}));
        return sel_result(s);
    };
    picture_from(s, bytes, p::f32(v, "width"), p::str(v, "altText").unwrap_or(""))
}

/// The picture of image `bytes` at the selection, `width` points wide (its own size at 96 ppi
/// without one), fitted to the column or the table cell it goes in, with alternative text `alt`; answers its id, media
/// key and size.
pub(crate) fn picture_from(s: &mut Session, bytes: Vec<u8>, width: Option<f32>, alt: &str) -> CmdResult {
    if bytes.len() > 200 << 20 {
        return Err(CmdError::Failed("image is larger than 200 MB".into()));
    }
    let (pw, ph) =
        kition_doc_render::image_size(&bytes).ok_or_else(|| CmdError::Failed("not a supported image (PNG, JPEG, GIF, WebP, BMP)".into()))?;
    let ext = match bytes.get(..4) {
        Some([0x89, b'P', b'N', b'G']) => "png",
        Some([0xFF, 0xD8, ..]) => "jpeg",
        Some([b'G', b'I', b'F', _]) => "gif",
        Some([b'R', b'I', b'F', b'F']) => "webp",
        Some([b'B', b'M', ..]) => "bmp",
        _ => "png",
    };
    let key = s.doc.add_media(bytes, ext);
    // Natural size at 96 ppi, fitted to where it goes.
    let max_w = kition_doc_layout::object_room(&s.doc, s.sel.focus.story, &s.sel.focus.path);
    let (mut w, mut h) = (pw as f32 * 0.75, ph as f32 * 0.75);
    if let Some(want) = width {
        let k = want.max(4.0) / w.max(1.0);
        w *= k;
        h *= k;
    }
    if w > max_w {
        h *= max_w / w;
        w = max_w;
    }
    let props = s.typing_props();
    let at = delete_selection(s)?;
    let obj = InlineObject::Image {
        stroke: Default::default(),
        effects: Default::default(),
        geometry: kition_doc_doc::drawing::rect(),
        media: key.clone(),
        w,
        h,
        alt: alt.to_string(),
        float: Float::default(),
        crop: kition_doc_doc::drawing::NO_CROP,
        ole: None,
        adjust: Default::default(),
        uid: 0,
    };
    let end = s.doc.insert_object(&at, obj, &props)?;
    let id = new_object_id(s, &at);
    s.sel = Selection { anchor: at, focus: end };
    Ok(json!({"id": id, "media": key, "width": w, "height": h}))
}

/// The preset `shape.insert` and `shape.change` take: `preset` (a DrawingML preset the catalog
/// draws) or the gallery's `kind` word (`rectangle`, `ellipse`…), a rectangle when neither.
pub(super) fn preset_param(v: &Value, cmd: &str) -> Result<String, CmdError> {
    if let Some(name) = p::str(v, "preset") {
        return match kition_office_core::preset::info(name) {
            Some(_) => Ok(name.to_string()),
            None => Err(CmdError::Params(format!("{cmd}: `{name}` is not a preset shape"))),
        };
    }
    let word = p::str(v, "kind").unwrap_or("rectangle");
    kition_doc_doc::drawing::gallery_preset(word).map(str::to_string).ok_or_else(|| {
        CmdError::Params(format!(
            "{cmd}: unknown shape `{word}` (rectangle, roundedRectangle, ellipse, triangle, diamond, line, arrow, star, heart, or a `preset`)"
        ))
    })
}

fn shape(s: &mut Session, v: &Value) -> CmdResult {
    // A text box (the gallery's Text Box shape): a rectangle made to hold text.
    let kind = if p::str(v, "kind") == Some("textBox") { DrawingKind::TextBox } else { DrawingKind::Shape };
    let preset = if kind == DrawingKind::TextBox { "rect".to_string() } else { preset_param(v, "shape.insert")? };
    let line = preset == "line";
    let w = p::f32(v, "width").unwrap_or(108.0).clamp(4.0, 2000.0);
    let h = p::f32(v, "height").unwrap_or(if line { 1.0 } else { 72.0 }).clamp(1.0, 2000.0);
    let paint = |key: &str| p::color(v, key).map_err(|e| CmdError::Params(format!("shape.insert: {e}")));
    let fill = match paint("fill")? {
        Some(c) => Fill::Solid(c),
        None if line => Fill::None,
        None => Fill::Solid(Rgb(0x15, 0x60, 0x82).into()),
    };
    let stroke = paint("stroke")?.unwrap_or_else(|| Rgb(0x0E, 0x40, 0x5A).into());
    let props = s.typing_props();
    let at = delete_selection(s)?;
    let mut obj = InlineObject::new_shape(kind, Geom::preset(&preset), w, h);
    if let InlineObject::Shape { fill: f, stroke: st, float, .. } = &mut obj {
        *f = fill;
        *st = kition_doc_doc::drawing::solid_line(stroke, 1.0);
        *float = Float { wrap: Wrap::Inline, ..Default::default() };
    }
    let end = s.doc.insert_object(&at, obj, &props)?;
    let id = new_object_id(s, &at);
    s.sel = Selection { anchor: at, focus: end };
    let mut answer = sel_result(s)?;
    answer["id"] = json!(id);
    Ok(answer)
}

/// The tool id (as `drawing.describe` names it and the `drawing.*` commands take it) of the
/// drawing object just inserted at `at`.
fn new_object_id(s: &mut Session, at: &Pos) -> Option<String> {
    s.doc.assign_object_ids();
    s.doc
        .para_at(at)
        .and_then(|p| p.object_at(at.off))
        .and_then(|o| o.tool_uid().map(|uid| kition_doc_doc::ids::object(uid, matches!(o, InlineObject::Equation { .. }))))
}

fn text_box(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::str(v, "text").unwrap_or("").to_string();
    super::check_text(&text, false)?;
    let w = p::f32(v, "width").unwrap_or(144.0).clamp(18.0, 2000.0);
    let h = p::f32(v, "height").unwrap_or(72.0).clamp(18.0, 2000.0);
    let id = s.doc.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text(&text, CharProps::default()))]);
    let props = s.typing_props();
    let at = delete_selection(s)?;
    let mut obj = InlineObject::new_shape(DrawingKind::TextBox, kition_doc_doc::drawing::rect(), w, h);
    if let InlineObject::Shape { fill, stroke, story, .. } = &mut obj {
        *fill = Fill::Solid(Rgb::WHITE.into());
        *stroke = kition_doc_doc::drawing::solid_line(Rgb::BLACK.into(), 0.75);
        *story = Some(id);
    }
    s.doc.insert_object(&at, obj, &props)?;
    let object = new_object_id(s, &at);
    // Type straight into the new box.
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Part(id)));
    Ok(json!({"id": object, "story": id}))
}

fn link(s: &mut Session, v: &Value) -> CmdResult {
    let Some(url) = p::str(v, "url").map(str::to_string) else {
        s.ui_requests.push(json!({"open": "link"}));
        return sel_result(s);
    };
    if url.is_empty() || url.len() > 4096 {
        return Err(CmdError::Params(format!(
            "link.insert: `url` is a web or mail address of 1 to 4096 bytes, such as \"https://example.com/page\" or \"mailto:someone@example.com\"; got {} bytes",
            url.len()
        )));
    }
    let style = Some("Hyperlink".to_string());
    if s.sel.is_collapsed() {
        let text = p::str(v, "text").unwrap_or(&url).to_string();
        super::check_text(&text, false)?;
        let mut props = s.typing_props();
        props.link = Some(url.clone());
        props.style = style;
        let at = s.sel.focus.clone();
        let end = s.doc.insert_text(&at, &text, &props)?;
        s.sel = Selection::caret(end);
        s.pending = Some(CharProps::default());
    } else {
        let (a, b) = s.sel.ordered();
        s.doc.format_range(&a, &b, &|c| {
            c.link = Some(url.clone());
            c.style = style.clone();
        })?;
    }
    sel_result(s)
}

fn bookmark(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?.trim().to_string();
    if name.is_empty() || name.contains(' ') || name.len() > 40 || name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Err(CmdError::Params("bookmark names start with a letter, have no spaces and at most 40 characters".into()));
    }
    // Replace an existing bookmark of the same name.
    for (_, pos) in s.doc.bookmarks().into_iter().filter(|(n, _)| *n == name).rev() {
        let para = s.doc.para_mut(pos.story, &pos.path)?;
        para.delete(pos.off, pos.off + kition_doc_doc::para::OBJ.len_utf8())?;
        let offs: Vec<usize> = para.object_offsets();
        if let Some(e) = offs.into_iter().find(|o| matches!(para.object_at(*o), Some(InlineObject::BookmarkEnd { name: n }) if *n == name)) {
            para.delete(e, e + kition_doc_doc::para::OBJ.len_utf8())?;
        }
    }
    let (a, b) = s.sel.ordered();
    let props = CharProps::default();
    let end = s.doc.insert_object(&b, InlineObject::BookmarkEnd { name: name.clone() }, &props)?;
    s.doc.insert_object(&a, InlineObject::BookmarkStart { name: name.clone() }, &props)?;
    let _ = end;
    sel_result(s)
}

fn hf_part(s: &mut Session, header: bool) -> Result<u32, CmdError> {
    let block = super::page::section_block(s)?;
    let sect = s.doc.section_mut(block).clone();
    let existing = if header { sect.headers.default } else { sect.footers.default };
    if let Some(id) = existing.filter(|id| s.doc.parts.contains_key(id)) {
        return Ok(id);
    }
    let style = if header { "Header" } else { "Footer" };
    let id = s.doc.add_part(if header { PartKind::Header } else { PartKind::Footer }, vec![para_block(Paragraph::new().styled(style))]);
    let sect = s.doc.section_mut(block);
    if header {
        sect.headers.default = Some(id);
    } else {
        sect.footers.default = Some(id);
    }
    Ok(id)
}

fn header_footer(s: &mut Session, v: &Value, header: bool) -> CmdResult {
    let id = hf_part(s, header)?;
    let style = if header { "Header" } else { "Footer" };
    if let Some(text) = p::str(v, "text") {
        super::check_text(text, false)?;
        let blocks = text.split('\n').map(|l| para_block(Paragraph::with_text(l, CharProps::default()).styled(style))).collect();
        s.doc.set_story(StoryRef::Part(id), blocks)?;
    } else if let Some(preset) = p::str(v, "preset") {
        let mut para = Paragraph::new().styled(style);
        match preset {
            "blankThree" => {
                para.insert_text(0, "[Type here]\t[Type here]\t[Type here]", &CharProps::default())?;
            }
            "title" => {
                para.insert_text(
                    0,
                    if s.doc.properties.title.is_empty() { "[Document title]" } else { &s.doc.properties.title },
                    &CharProps::default(),
                )?;
                para.props.align = Some(Align::Center);
            }
            "pageNumber" => {
                para.props.align = Some(Align::Center);
                para.insert_object(
                    0,
                    InlineObject::Field { instr: "PAGE".into(), result: "1".into(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
                    &CharProps::default(),
                )?;
            }
            _ => {
                para.insert_text(0, "[Type here]", &CharProps::default())?;
            }
        }
        s.doc.set_story(StoryRef::Part(id), vec![para_block(para)])?;
    }
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Part(id)));
    Ok(json!({"story": id}))
}

fn edit_hf(s: &mut Session, header: bool) -> CmdResult {
    let id = hf_part(s, header)?;
    s.touch();
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Part(id)));
    Ok(json!({"story": id}))
}

fn page_number(s: &mut Session, v: &Value) -> CmdResult {
    let position = p::str(v, "position").unwrap_or("bottom");
    if !["top", "bottom", "current"].contains(&position) {
        return Err(CmdError::Params(format!("pageNumber.insert: `position` is one of top, bottom, current; got `{position}`")));
    }
    let align = match p::str(v, "align").unwrap_or("center") {
        "left" => Align::Left,
        "right" => Align::Right,
        "center" => Align::Center,
        other => return Err(CmdError::Params(format!("pageNumber.insert: `align` is one of left, center, right; got `{other}`"))),
    };
    let x_of_y = p::str(v, "format").is_some_and(|f| f.contains("of"));
    let field = number_field("PAGE");
    if position == "current" {
        // At the caret, in its formatting: "Page X of Y" with bold numbers like the header and
        // footer's, and the caret's paragraph aligned when `align` is given.
        let props = s.typing_props();
        let at = delete_selection(s)?;
        let mut end = at.clone();
        if x_of_y {
            let bold = CharProps { bold: Some(true), ..props.clone() };
            end = s.doc.insert_text(&end, "Page ", &props)?;
            end = s.doc.insert_object(&end, field, &bold)?;
            end = s.doc.insert_text(&end, " of ", &props)?;
            end = s.doc.insert_object(&end, number_field("NUMPAGES"), &bold)?;
        } else {
            end = s.doc.insert_object(&end, field, &props)?;
        }
        if p::str(v, "align").is_some() {
            let para = s.doc.para_mut(end.story, &end.path)?;
            para.props.align = Some(align);
            para.touch();
        }
        s.sel = Selection::caret(end);
        return sel_result(s);
    }
    let header = position == "top";
    let id = hf_part(s, header)?;
    let story = StoryRef::Part(id);
    // A number already there gives way to the new one, wherever it is; the text around it stays.
    let there = s.doc.para_paths(story).into_iter().find_map(|path| {
        let range = page_number_in(s.doc.para(story, &path)?, x_of_y)?;
        Some((path, range))
    });
    if let Some((path, range)) = there {
        let para = s.doc.para_mut(story, &path)?;
        let alone = range == (0..para.len());
        let props = para.props_of_char(range.start).clone();
        para.delete(range.start, range.end)?;
        write_page_number(para, range.start, x_of_y, &props)?;
        if alone {
            para.props.align = Some(align);
            para.touch();
        }
        return Ok(json!({"story": id}));
    }
    let mut para = Paragraph::new().styled(if header { "Header" } else { "Footer" });
    para.props.align = Some(align);
    para.props.tabs = Some(vec![TabStop { pos: 0.0, align: TabAlign::Clear, leader: Default::default() }]);
    write_page_number(&mut para, 0, x_of_y, &CharProps::default())?;
    let blocks = s.doc.story_mut(story)?;
    if blocks.iter().all(|block| matches!(&**block, Block::Para(p) if p.text.trim().is_empty())) {
        s.doc.set_story(story, vec![para_block(para)])?;
        return Ok(json!({"story": id}));
    }
    // What the header or footer says stays: the number goes on a line of its own after it, or on the
    // empty line it ends with.
    if let Some(Block::Para(last)) = blocks.last().map(|block| &**block)
        && last.is_empty()
    {
        para.props.para_id = last.props.para_id;
        blocks.pop();
    }
    blocks.push(para_block(para));
    Ok(json!({"story": id}))
}

/// The field `name` of a page number, not computed yet.
fn number_field(name: &str) -> InlineObject {
    InlineObject::Field { instr: name.into(), result: "1".into(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() }
}

/// Writes the page number at `at` in `para`, formatted as `props`: the number, or "Page X of Y" with
/// bold numbers.
fn write_page_number(para: &mut Paragraph, at: usize, x_of_y: bool, props: &CharProps) -> Result<(), CmdError> {
    if !x_of_y {
        para.insert_object(at, number_field("PAGE"), props)?;
        return Ok(());
    }
    let bold = CharProps { bold: Some(true), ..props.clone() };
    let len = kition_doc_doc::para::OBJ.len_utf8();
    let at = at + para.insert_text(at, PAGE_WORD, props)?;
    para.insert_object(at, number_field("PAGE"), &bold)?;
    let at = at + len;
    let at = at + para.insert_text(at, OF_WORD, props)?;
    para.insert_object(at, number_field("NUMPAGES"), &bold)?;
    Ok(())
}

/// The words of "Page X of Y".
const PAGE_WORD: &str = "Page ";
const OF_WORD: &str = " of ";

/// Where the page number of a header's or footer's paragraph is: its PAGE field, with the words and
/// the number of pages of "Page X of Y" when it is one. `x_of_y`: a "Page X of Y" takes its place,
/// so a "Page " written before the number goes with it.
fn page_number_in(para: &Paragraph, x_of_y: bool) -> Option<std::ops::Range<usize>> {
    let is = |off: usize, name: &str| matches!(para.object_at(off), Some(InlineObject::Field { instr, .. }) if kition_doc_layout::fields::field_name(instr) == name);
    let at = para.object_offsets().into_iter().find(|off| is(*off, "PAGE"))?;
    let end = at + kition_doc_doc::para::OBJ.len_utf8();
    let pages = end + OF_WORD.len();
    let of_pages = para.text.get(end..).is_some_and(|rest| rest.starts_with(OF_WORD)) && is(pages, "NUMPAGES");
    let word = (of_pages || x_of_y) && para.text.get(..at).is_some_and(|before| before.ends_with(PAGE_WORD));
    Some(if word { at - PAGE_WORD.len() } else { at }..if of_pages { pages + kition_doc_doc::para::OBJ.len_utf8() } else { end })
}

fn date_time(s: &mut Session, v: &Value) -> CmdResult {
    let fmt = p::str(v, "format").unwrap_or("M/d/yyyy");
    let text = format_date(fmt);
    if p::bool(v, "update").unwrap_or(false) {
        let props = s.typing_props();
        let at = delete_selection(s)?;
        let end = s.doc.insert_object(
            &at,
            InlineObject::Field { instr: format!("DATE \\@ \"{fmt}\""), result: text, locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
            &props,
        )?;
        s.sel = Selection::caret(end);
    } else {
        type_text(s, &text)?;
    }
    sel_result(s)
}

/// Format today's date with a Word picture (`M/d/yyyy`, `MMMM d, yyyy`, `yyyy-MM-dd`, `dddd`…).
pub fn format_date(fmt: &str) -> String {
    let iso = super::now_iso();
    let y: i64 = iso.get(0..4).and_then(|x| x.parse().ok()).unwrap_or(2026);
    let m: usize = iso.get(5..7).and_then(|x| x.parse().ok()).unwrap_or(1);
    let d: u32 = iso.get(8..10).and_then(|x| x.parse().ok()).unwrap_or(1);
    let hh: u32 = iso.get(11..13).and_then(|x| x.parse().ok()).unwrap_or(0);
    let mm: u32 = iso.get(14..16).and_then(|x| x.parse().ok()).unwrap_or(0);
    let ss: u32 = iso.get(17..19).and_then(|x| x.parse().ok()).unwrap_or(0);
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    const DAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
    // Days since the epoch, for the weekday.
    let days_since = (super::now_unix() / 86_400) as usize;
    let month = MONTHS.get(m.saturating_sub(1)).copied().unwrap_or("January");
    let day = DAYS.get(days_since % 7).copied().unwrap_or("Monday");
    let mut out = String::new();
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars.get(i).copied().unwrap_or(' ');
        // `am/pm` (any case) is one token: AM or PM.
        if chars.get(i..i + 5).is_some_and(|w| w.iter().collect::<String>().eq_ignore_ascii_case("am/pm")) {
            out.push_str(if hh < 12 { "AM" } else { "PM" });
            i += 5;
            continue;
        }
        let mut n = 1;
        while chars.get(i + n) == Some(&c) {
            n += 1;
        }
        match (c, n) {
            ('y', 4..) => out.push_str(&format!("{y:04}")),
            ('y', _) => out.push_str(&format!("{:02}", y % 100)),
            ('M', 4..) => out.push_str(month),
            ('M', 3) => out.push_str(month.get(..3).unwrap_or(month)),
            ('M', 2) => out.push_str(&format!("{m:02}")),
            ('M', 1) => out.push_str(&m.to_string()),
            ('d', 4..) => out.push_str(day),
            ('d', 3) => out.push_str(day.get(..3).unwrap_or(day)),
            ('d', 2) => out.push_str(&format!("{d:02}")),
            ('d', 1) => out.push_str(&d.to_string()),
            ('H', 2..) => out.push_str(&format!("{hh:02}")),
            ('H', _) => out.push_str(&hh.to_string()),
            ('h', _) => out.push_str(&(if hh.is_multiple_of(12) { 12 } else { hh % 12 }).to_string()),
            ('m', 2..) => out.push_str(&format!("{mm:02}")),
            ('m', _) => out.push_str(&mm.to_string()),
            ('s', 2..) => out.push_str(&format!("{ss:02}")),
            ('s', _) => out.push_str(&ss.to_string()),
            ('a' | 'A', _) => out.push_str(if hh < 12 { "AM" } else { "PM" }),
            _ => {
                for _ in 0..n {
                    out.push(c);
                }
            }
        }
        i += n;
    }
    out
}

/// Insert › Symbol: the character at the caret, in its own font when `font` names one (the rest of
/// the text keeps the caret's font).
fn symbol(s: &mut Session, v: &Value) -> CmdResult {
    let c = p::req_str(v, "char")?;
    if c.is_empty() || c.chars().count() > 64 {
        return Err(CmdError::Params(format!("symbol.insert: `char` is 1 to 64 characters, such as \"©\" or \"→\"; got {}", c.chars().count())));
    }
    if v.get("font").is_some() {
        return Err(CmdError::Params("symbol.insert: the symbol's font family is `fontFamily`, not `font`".into()));
    }
    let font = match v.get("fontFamily") {
        None | Some(Value::Null) => None,
        Some(Value::String(f)) => Some(f.trim()).filter(|f| !f.is_empty()),
        Some(other) => return Err(CmdError::Params(format!("symbol.insert: `fontFamily` is a font family name (a string), not {other}"))),
    };
    let Some(font) = font else {
        type_text(s, c)?;
        return sel_result(s);
    };
    if font.len() > 256 {
        return Err(CmdError::Params(format!("symbol.insert: `fontFamily` is a font family name, at most 256 bytes; got {} bytes", font.len())));
    }
    let base = s.typing_props();
    let mut props = base.clone();
    props.font = Some(font.to_string());
    s.pending = Some(props);
    let r = type_text(s, c);
    // Typing on after the symbol goes on in the text's own font.
    s.pending = Some(base);
    r?;
    sel_result(s)
}

fn field(s: &mut Session, v: &Value) -> CmdResult {
    if v.get("instr").is_some() {
        return Err(CmdError::Params("field.insert: `instr` is `code`, as the field stores it".into()));
    }
    let instr = p::req_str(v, "code")?.trim().to_string();
    if instr.is_empty() || instr.len() > 4096 {
        return Err(CmdError::Params(format!(
            "field.insert: `code` is a field code of 1 to 4096 bytes, such as \"PAGE\", \"NUMPAGES\" or \"REF intro \\h\"; got {} bytes",
            instr.len()
        )));
    }
    let mut result = p::str(v, "result").unwrap_or("").to_string();
    let mut props = s.typing_props();
    if kition_doc_doc::ListField::of(&instr).is_some() {
        // Its entries are the paragraphs after it.
        result.clear();
        super::citations::mark_own(s, &mut props);
    }
    let at = delete_selection(s)?;
    let field = InlineObject::Field { instr: instr.clone(), result, locked: false, code_runs: Vec::new(), code_fields: Vec::new() };
    let end = s.doc.insert_object(&at, field, &props)?;
    s.sel = Selection::caret(end);
    let left = super::references::field_added(s, &instr, &at).unwrap_or_default();
    Ok(super::citations::told(sel_result(s)?, &left))
}

/// Insert › Cover Page: one page of its own paragraphs before the document, with the title (the
/// document's Title property, else a prompt), subtitle (its Subject), author (its Author, else the
/// user) and, when given, a date; the page ends with a page break. The cover's paragraphs are new
/// blocks, so they never take on the paragraph the caret is in, and their spacing is set from the
/// first section's page so the cover fits on its page at any page size. The caret stays where it
/// was.
fn cover_page(s: &mut Session, v: &Value) -> CmdResult {
    let or = |key: &str, own: &str, prompt: &str| {
        p::str(v, key).map(str::to_owned).unwrap_or_else(|| if own.is_empty() { prompt.to_owned() } else { own.to_owned() })
    };
    let title = or("title", &s.doc.properties.title, "Document Title");
    let subtitle = or("subtitle", &s.doc.properties.subject, "Document subtitle");
    let author = or("author", &s.doc.properties.author, &s.author);
    let date = p::str(v, "date").filter(|d| !d.is_empty());
    let (page_height, top, bottom) =
        s.doc.sections().first().map(|(_, sp)| (sp.page_height, sp.margin_top, sp.margin_bottom)).unwrap_or((792.0, 72.0, 72.0));
    // The room between the margins; the title starts a fifth of the way down and the author's
    // lines sit two fifths below it, leaving the rest for the text and its spacing.
    let room = (page_height - top - bottom).max(72.0);
    let accent = Rgb(0x15, 0x60, 0x82);
    let spaced = |mut p: Paragraph, before: f32| {
        p.props.space_before = Some(before);
        p.props.keep_next = Some(true);
        p
    };
    // 44 pt on a Letter or A4 page, smaller on small pages.
    let title_size = (room / 14.0).clamp(24.0, 44.0).round();
    let mut t = spaced(
        Paragraph::with_text(&title, CharProps { size: Some(title_size), color: Some(accent.into()), ..Default::default() }).styled("Title"),
        (room * 0.2).round(),
    );
    t.props.borders = Some(kition_doc_doc::props::Borders {
        bottom: Some(kition_doc_doc::props::Border {
            style: kition_doc_doc::props::BorderStyle::Single,
            width: 2.0,
            color: Some(accent.into()),
            space: 6.0,
            color_kept: None,
        }),
        ..Default::default()
    });
    let mut blocks = vec![t, Paragraph::with_text(&subtitle, CharProps::default()).styled("Subtitle")];
    blocks.push(spaced(
        Paragraph::with_text(&author, CharProps { bold: Some(true), color: Some(accent.into()), ..Default::default() }),
        (room * 0.4).round(),
    ));
    if let Some(date) = date {
        blocks.push(Paragraph::with_text(date, CharProps::default()));
    }
    if let Some(last) = blocks.last_mut() {
        last.props.keep_next = None;
        let end = last.len();
        last.insert_text(end, "\u{000C}", &CharProps::default())?;
    }
    let n = blocks.len() as u32;
    for (i, block) in blocks.into_iter().enumerate() {
        s.doc.insert_block(StoryRef::Body, &Path::top(i), Block::Para(block))?;
    }
    // The caret and selection stay on the text they were on, now `n` blocks further down.
    for pos in [&mut s.sel.anchor, &mut s.sel.focus] {
        if pos.story == StoryRef::Body
            && let Some(first) = pos.path.0.first_mut()
        {
            *first = first.saturating_add(n);
        }
    }
    sel_result(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        let data = b"hello world!?";
        assert_eq!(base64_decode(&base64_encode(data)).unwrap(), data);
        assert!(base64_decode("!!!").is_none());
    }

    /// Insert › Symbol with a font: only the symbol takes it, the caret's font carries on after.
    #[test]
    fn symbol_takes_its_own_font() {
        let mut s = Session::new(kition_doc_doc::Document::from_text("ab"));
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("symbol.insert", &json!({"char": "\u{2665}", "fontFamily": "DejaVu Sans"})).unwrap();
        s.run("text.insert", &json!({"text": "c"})).unwrap();
        let p = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
        assert_eq!(p.text, "ab\u{2665}c");
        assert_eq!(p.props_of_char(2).font.as_deref(), Some("DejaVu Sans"), "the symbol");
        assert_eq!(p.props_of_char(5).font, None, "typing after it (byte offsets)");
        assert!(s.run("symbol.insert", &json!({"char": ""})).is_err());
    }

    #[test]
    fn date_pictures() {
        let d = format_date("yyyy-MM-dd");
        assert_eq!(d.len(), 10);
        assert!(format_date("MMMM d, yyyy").contains(", "));
        let t = format_date("h:mm:ss am/pm");
        assert!(t.ends_with(" AM") || t.ends_with(" PM"), "{t}");
        assert_eq!(t.matches(':').count(), 2, "{t}");
        use super::super::references::date_picture;
        assert_eq!(date_picture(r#"DATE \@ "MMMM d, yyyy" \* MERGEFORMAT"#).as_deref(), Some("MMMM d, yyyy"));
        assert_eq!(date_picture(r#"TIME \@ HH:mm"#).as_deref(), Some("HH:mm"));
        assert_eq!(date_picture("DATE"), None);
    }
}
