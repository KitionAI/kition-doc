//! What an agent reads of a document to write in it, in one answer (`content` of `file.inspect`,
//! which `doc_inspect` gives): every paragraph with its id, text and formatting, those of every table
//! cell, header and footer too, the page, the named fields, and what a protected document takes.
//!
//! Formatting is what is in effect (the styles, then what the paragraph and its text set), listed
//! once in `formats` and named from there: `paragraph` in the members `paragraph.set` takes and
//! `text` in those `format.set` takes, so it is written back as it is read. A member left out is at
//! its default: a block without a `kind` is a paragraph, one without a `style` has the document's own.

use std::collections::HashMap;

use kition_doc_doc::drawing::DrawingKind;
use kition_doc_doc::para::OBJ;
use kition_doc_doc::props::{ParaProps, VMerge};
use kition_doc_doc::styles::StyleSheet;
use kition_doc_doc::table::Table;
use kition_doc_doc::{Block, Blocks, Document, InlineObject, Paragraph, PartKind, StoryRef, ids};
use kition_doc_layout::{DocLayout, Page, Placed};
use serde_json::{Map, Value, json};

/// The blocks of a cell, a header or a footer listed.
const MAX_BLOCKS: usize = 2000;
/// Tables inside tables listed.
const MAX_DEPTH: usize = 4;
/// The most runs of a paragraph listed.
const MAX_RUNS: usize = 50;

/// The members of a paragraph's formatting an agent reads here.
const PARAGRAPH: &[&str] = &[
    "align",
    "alignLast",
    "indentLeft",
    "indentRight",
    "indentFirstLine",
    "spaceBefore",
    "spaceAfter",
    "lineSpacing",
    "keepWithNext",
    "pageBreakBefore",
    "outlineLevel",
    "shading",
    "borders",
    "rightToLeft",
    "dropCap",
];
/// The members of a text's formatting an agent reads here.
const TEXT: &[&str] = &[
    "fontFamily",
    "fontFamilyEastAsian",
    "fontSize",
    "bold",
    "italic",
    "underline",
    "strikethrough",
    "color",
    "highlight",
    "shading",
    "baseline",
    "caps",
    "hidden",
    "spacing",
    "scale",
    "link",
];

/// The formats met so far, each listed once.
struct Formats<'a> {
    styles: &'a StyleSheet,
    names: HashMap<String, String>,
    list: Map<String, Value>,
}

impl Formats<'_> {
    fn name(&mut self, format: Value) -> String {
        let key = format.to_string();
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        let name = format!("f{}", self.names.len() + 1);
        self.names.insert(key, name.clone());
        self.list.insert(name.clone(), format);
        name
    }
}

/// `props`' members named in `names`, without those that say the default.
fn members(props: impl serde::Serialize, names: &[&str]) -> Map<String, Value> {
    let Ok(Value::Object(mut all)) = serde_json::to_value(props) else { return Map::new() };
    names
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), all.remove(*name)?)))
        .filter(|(name, v)| {
            let zero = v.as_f64() == Some(0.0) && name != "outlineLevel";
            let one = v.as_f64() == Some(1.0) && (name == "lineSpacing" || name == "scale");
            !(zero || one || *v == json!(false) || *v == json!("none") || *v == json!({ "auto": true }))
        })
        .collect()
}

/// What the `text` of paragraph `p` leaves out and a position counts as one character: each picture,
/// drawing, field, equation, note reference and end of a bookmark, with its kind as the paragraph
/// stores it, its place, `off`, the text it shows (a field's last result), and the `id` of one that
/// `drawing.describe` lists. A comment takes no place.
pub fn objects(p: &Paragraph) -> Vec<Value> {
    let places = p.object_offsets().into_iter().map(|at| p.scalar_of_byte(at));
    places
        .zip(&p.objects)
        .filter_map(|(off, object)| {
            let kind = match object {
                InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. } => return None,
                InlineObject::Image { .. } => "image",
                InlineObject::Graphic { .. } => "graphic",
                InlineObject::Group { .. } => "group",
                InlineObject::Field { .. } => "field",
                InlineObject::FieldStart { .. } => "fieldStart",
                InlineObject::FieldEnd => "fieldEnd",
                InlineObject::NoteRef { .. } => "noteRef",
                InlineObject::BookmarkStart { .. } => "bookmarkStart",
                InlineObject::BookmarkEnd { .. } => "bookmarkEnd",
                InlineObject::Equation { .. } => "equation",
                InlineObject::Opaque { .. } => "opaque",
                InlineObject::Shape { kind: DrawingKind::Shape, .. } => "shape",
                InlineObject::Shape { kind: DrawingKind::TextBox, .. } => "textBox",
                InlineObject::Shape { kind: DrawingKind::Ink, .. } => "ink",
            };
            let mut listed = json!({ "off": off, "kind": kind });
            if let Some(uid) = object.tool_uid().filter(|uid| *uid > 0 && super::drawing::is_drawing(object)) {
                listed["id"] = json!(ids::shape(uid));
            }
            let text: String = object.plain_text().chars().take(200).collect();
            if !text.is_empty() {
                listed["text"] = json!(text);
            }
            Some(listed)
        })
        .collect()
}

/// Paragraph `p` as an agent reads it.
fn paragraph(p: &Paragraph, formats: &mut Formats<'_>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(id) = p.props.para_id {
        out.insert("id".into(), json!(ids::paragraph(id)));
    }
    if let Some(style) = p.props.style.as_deref().filter(|style| *style != "Normal") {
        out.insert("style".into(), json!(style));
    }
    out.insert("text".into(), json!(p.text.chars().filter(|c| *c != OBJ).collect::<String>()));
    let objects = objects(p);
    if !objects.is_empty() {
        out.insert("objects".into(), json!(objects));
    }
    let mut props: ParaProps = formats.styles.effective_para(&p.props, None);
    props.style = None;
    let set = members(&props, PARAGRAPH);
    let text = |c: &kition_doc_doc::props::CharProps| members(formats.styles.effective_char(p.props.style.as_deref(), None, c), TEXT);
    // The text's runs by their formatting here, those side by side that read the same as one.
    let mut runs: Vec<(usize, usize, Map<String, Value>)> = Vec::new();
    for (range, c) in p.run_ranges() {
        let (start, end) = (p.scalar_of_byte(range.start), p.scalar_of_byte(range.end));
        // A run of comment markers or bookmarks alone is no text.
        let marks = |(i, _)| p.object_at(range.start + i).is_some_and(InlineObject::is_range_end);
        if start == end || p.text.get(range.clone()).is_some_and(|t| t.char_indices().all(marks)) {
            continue;
        }
        let format = text(c);
        if let Some(last) = runs.last_mut().filter(|last| last.2 == format) {
            last.1 = end;
        } else if runs.len() < MAX_RUNS {
            runs.push((start, end, format));
        } else {
            break;
        }
    }
    let first = runs.first().map_or_else(|| text(&p.mark), |r| r.2.clone());
    out.insert("format".into(), json!(formats.name(json!({ "paragraph": set, "text": first }))));
    if runs.len() > 1 {
        let runs: Vec<Value> = runs
            .into_iter()
            .map(|(start, end, text)| json!({ "start": start, "end": end, "format": formats.name(json!({ "text": text })) }))
            .collect();
        out.insert("runs".into(), json!(runs));
    }
    if let Some(n) = p.props.numbering.filter(|n| n.num != 0) {
        out.insert("list".into(), json!({ "list": n.num, "level": n.level }));
    }
    if p.section.is_some() {
        out.insert("sectionBreak".into(), json!(true));
    }
    out
}

/// Table `t` as an agent reads it: its columns' widths, and its cells by row, each with all its
/// paragraphs.
fn table(t: &Table, formats: &mut Formats<'_>, depth: usize) -> Map<String, Value> {
    let rows: Vec<Value> = t
        .rows
        .iter()
        .map(|row| {
            let cells: Vec<Value> = row
                .cells
                .iter()
                .map(|cell| {
                    let mut c = Map::new();
                    if cell.span() > 1 {
                        c.insert("columnSpan".into(), json!(cell.span()));
                    }
                    if cell.props.vmerge == VMerge::Continue {
                        c.insert("mergedUp".into(), json!(true));
                    }
                    c.insert("paragraphs".into(), json!(blocks(&cell.blocks, formats, depth + 1)));
                    Value::Object(c)
                })
                .collect();
            let mut r = Map::new();
            if let Some(h) = row.props.height {
                r.insert("height".into(), json!(h));
            }
            if row.props.columns_before > 0 {
                r.insert("columnsBefore".into(), json!(row.props.columns_before));
            }
            r.insert("cells".into(), json!(cells));
            Value::Object(r)
        })
        .collect();
    let mut out = Map::new();
    if let Some(id) = t.id {
        out.insert("id".into(), json!(ids::table(id)));
    }
    out.insert("kind".into(), json!("table"));
    if let Some(style) = &t.props.style {
        out.insert("style".into(), json!(style));
    }
    out.insert("columnWidths".into(), json!(t.grid));
    out.insert("rows".into(), json!(rows));
    out
}

fn blocks(list: &Blocks, formats: &mut Formats<'_>, depth: usize) -> Vec<Value> {
    // Of the body all: the host cuts it, and answers any part of it that is asked for.
    list.iter()
        .take(if depth == 0 { usize::MAX } else { MAX_BLOCKS })
        .enumerate()
        .filter_map(|(i, b)| {
            let mut o = match &**b {
                Block::Para(p) => paragraph(p, formats),
                Block::Table(t) if depth < MAX_DEPTH => table(t, formats, depth),
                Block::Table(_) => return None,
            };
            if depth == 0 {
                o.insert("index".into(), json!(i));
            }
            Some(Value::Object(o))
        })
        .collect()
}

/// Whether there is anything in `list` but empty paragraphs.
fn shows(list: &Blocks) -> bool {
    list.iter().any(|block| match &**block {
        Block::Para(p) => !p.text.trim().is_empty(),
        Block::Table(t) => t.rows.iter().flat_map(|row| &row.cells).any(|cell| shows(&cell.blocks)),
    })
}

/// The first and the last block of the body on each page, counted from 0 as `paragraphs` lists them (a
/// blank page has none): what a page holds, for a read of that page alone.
fn page_spans(layout: &DocLayout) -> Vec<Value> {
    let on = |page: &Page| {
        let blocks = page.items.iter().filter_map(|item| match item {
            Placed::Lines { story: StoryRef::Body, path, .. } => path.0.first().copied(),
            _ => None,
        });
        blocks.fold(None, |span: Option<(u32, u32)>, block| Some(span.map_or((block, block), |(from, to)| (from.min(block), to.max(block)))))
    };
    layout.pages.iter().map(|page| on(page).map_or_else(|| json!([]), |(from, to)| json!([from, to]))).collect()
}

/// The document as an agent reads it (see the module docs), laid out in `layout`. A header or footer
/// with nothing in it is left out.
pub fn content(doc: &Document, layout: &DocLayout) -> Value {
    let mut formats = Formats { styles: &doc.styles, names: HashMap::new(), list: Map::new() };
    let paragraphs = blocks(&doc.body, &mut formats, 0);
    let mut out = Map::new();
    for (name, kind) in [("headers", PartKind::Header), ("footers", PartKind::Footer)] {
        let parts: Vec<Value> = doc
            .parts
            .values()
            .filter(|p| p.kind == kind && shows(&p.blocks))
            .map(|p| json!({ "paragraphs": blocks(&p.blocks, &mut formats, 1) }))
            .collect();
        if !parts.is_empty() {
            out.insert(name.into(), json!(parts));
        }
    }
    let fields = super::forms::brief(doc);
    if !fields.is_empty() {
        out.insert("fields".into(), json!(fields));
    }
    // What a protected document takes: its fields (`forms`), comments, tracked changes, or nothing.
    if let Some(mode) = &doc.settings.protection {
        out.insert("protection".into(), json!(mode));
    }
    // The page as `page.section` answers it and `page.pageSetup` takes it, the last section's.
    out.insert("page".into(), page(doc));
    out.insert("pages".into(), json!(page_spans(layout)));
    out.insert("total".into(), json!(doc.body.len()));
    out.insert("formats".into(), Value::Object(formats.list));
    out.insert("paragraphs".into(), json!(paragraphs));
    let mut out = Value::Object(out);
    round(&mut out);
    out
}

/// Takes the noise of single precision out of the numbers in `value` (`35.400001525878906`), which
/// are lengths in points and shares.
fn round(value: &mut Value) {
    match value {
        Value::Number(n) if n.is_f64() => {
            if let Some(n) = n.as_f64() {
                *value = json!((n * 1000.0).round() / 1000.0);
            }
        }
        Value::Object(members) => members.values_mut().for_each(round),
        Value::Array(items) => items.iter_mut().for_each(round),
        _ => {}
    }
}

/// The last section's page, in the members `page.pageSetup {section}` takes, and how many sections
/// there are.
fn page(doc: &Document) -> Value {
    let sections = doc.sections();
    let mut page = match sections.last().map(|(_, s)| serde_json::to_value(s)) {
        Some(Ok(Value::Object(all))) => all,
        _ => Map::new(),
    };
    page.retain(|name, v| match name.as_str() {
        "pageSize" | "orientation" | "margins" | "headerDistance" | "footerDistance" | "grid" => true,
        "columns" => v["count"].as_u64().is_some_and(|n| n > 1),
        "verticalAlign" => *v != json!("top"),
        _ => false,
    });
    if sections.len() > 1 {
        page.insert("sections".into(), json!(sections.len()));
    }
    Value::Object(page)
}
