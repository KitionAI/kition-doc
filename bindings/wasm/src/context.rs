//! Call context: the editor state a command may read besides its
//! parameters, which a host saves before an agent's call, sets for each step (`on`) and puts back
//! after it, so an agent's call never depends on, nor leaves behind, where the person's caret,
//! selection or page is.
//!
//! The editor state is the selection (anchor and focus), the drawing objects added to it with
//! Shift, the caret's pending character formatting, where the caret returns to from a header,
//! the caret's goal column and the page the caret was last seen on. `on` names paragraphs by
//! their ids (`para:` and eight hex digits, as `doc_inspect` lists them), or a range of one
//! paragraph's text as `{"para": <id>, "start": n, "end": n}`
//! (offsets in Unicode scalar values into the paragraph's text, as `select.range` counts a
//! position's `off`): the selection becomes
//! the whole of each named paragraph (from the first one's start to the last one's end, in one
//! story), or that range. What is between two named paragraphs is not named, and no command acts
//! on it (`aim`). A drawing object is named in a command's own `ids`, never in `on`.
//! A part (`page:3`, `para:…`, `table:…`, as `doc_inspect` lists them) puts the caret at its
//! start, on its page. Doc has no time.
use kition_doc_engine::doc::{Document, Pos, StoryRef, ids};
use kition_doc_engine::{Selection, Session};
use kition_kit::CallContext;
use serde_json::{Value, json};

use crate::DocDocument;
use crate::aim::NamedParagraphs;

/// The keys and JSON Pointers of `inspect()` that are the editing session, not the file: the
/// kit's editor-state list (kition-headless's volatile keys and `testing::check_context`).
pub const EDITOR_STATE: &[&str] = &[
    // The session's count of its edits, which the editor repaints by: a document reopened (a run
    // rolled back) counts again, so it says nothing about the document.
    "/documentRevision",
    "/page",
    "/caret",
    "/preedit",
    "/inputAt",
    "/selected",
    "/selectedWords",
    "/selectionCounted",
    "/findSeed",
    "/story",
    "/equation",
    "/shape",
    "/shapes",
    "/picture",
    "/chart",
    "/escape",
    "/all",
    "/painter",
    "/cells",
    "/selectsTable",
    "/pasted",
];

/// A range of one paragraph's text a step's `on` names: `{"para": <id>, "start": n, "end": n}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OnRange {
    /// The paragraph's tool id.
    pub(crate) id: String,
    /// Where the range starts and ends in the paragraph, as byte offsets into its text (`on`
    /// writes them in Unicode scalar values, as `select.range` counts a position's `off`).
    pub(crate) start: usize,
    pub(crate) end: usize,
}

/// How a range in `on` is written, for the errors that refuse one.
const RANGE_FORM: &str = r#"{"para": "<paragraph id as doc_query lists it>", "start": <offset>, "end": <offset>} (offsets in Unicode scalar values into the paragraph's text, as select.range counts `off`, start <= end)"#;

/// The range `value` names, where it is, or why it is no range of the document.
fn on_range(doc: &Document, value: &Value) -> Result<(OnRange, Pos), String> {
    let Some(members) = value.as_object() else { return Err(format!("`on` item {value} is not a range: write it as {RANGE_FORM}")) };
    if let Some(name) = members.keys().find(|name| !matches!(name.as_str(), "para" | "start" | "end")) {
        return Err(format!("`on` item {value}: a range has no member `{name}`; write it as {RANGE_FORM}"));
    }
    let id = members
        .get("para")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("`on` item {value}: `para` is the paragraph's id; write the range as {RANGE_FORM}"))?;
    let at = paragraph(doc, id).ok_or_else(|| {
        format!("`on` item {value}: `{id}` names no paragraph of the document (its id as doc_inspect lists it, `para:` and eight hex digits)")
    })?;
    let offset = |name: &str| {
        members.get(name).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).ok_or_else(|| {
            format!("`on` item {value}: `{name}` is a whole number from 0, the offset in the paragraph; write the range as {RANGE_FORM}")
        })
    };
    let (start, end) = (offset("start")?, offset("end")?);
    let Some(para) = doc.para_at(&at) else { return Err(format!("`on` item {value}: `{id}` names no paragraph of the document")) };
    let len = para.scalar_len();
    if start > end || end > len {
        return Err(format!(
            "`on` item {value}: `start` {start} and `end` {end} are not a range of paragraph `{id}`, whose text ends at {len}; give 0 <= start <= end <= {len}, or the id alone for the whole paragraph (`\"on\": [\"{id}\"]`)"
        ));
    }
    // Offsets count characters; the range keeps the paragraph's byte offsets, comment markers at
    // its ends left outside.
    let (start, end) = (Pos { off: para.byte_of_scalar(start), ..at.clone() }, Pos { off: para.byte_of_scalar(end), ..at.clone() });
    let (start, end) = doc.text_range(&start, &end);
    Ok((OnRange { id: id.to_owned(), start: start.off, end: end.off }, at))
}

/// Where paragraph `id` (`para:` and eight hex digits) is: its story and path.
pub(crate) fn paragraph(doc: &Document, id: &str) -> Option<Pos> {
    let want = kition_doc_engine::doc::ids::parse_paragraph(id)?;
    let stories = std::iter::once(StoryRef::Body).chain(doc.parts.keys().map(|k| StoryRef::Part(*k)));
    for story in stories {
        for path in doc.para_paths(story) {
            let pos = Pos::new(story, path, 0);
            if doc.para_at(&pos).is_some_and(|p| p.props.para_id == Some(want)) {
                return Some(pos);
            }
        }
    }
    None
}

/// The paragraphs of table `id` (`table:` and eight hex digits), of every cell of it and of the
/// tables in them, in document order. None when the document has no such table.
fn paragraphs_of_table(doc: &Document, id: &str) -> Option<Vec<Pos>> {
    let want = ids::parse_table(id)?;
    let stories = std::iter::once(StoryRef::Body).chain(doc.parts.keys().map(|k| StoryRef::Part(*k)));
    for story in stories {
        // A paragraph's path in a table is the table's, a row, a cell and a block.
        let within = |path: &kition_doc_engine::doc::Path| {
            let mut inner = path.clone();
            while let Some((table, _, _)) = inner.cell() {
                if doc.table(story, &table).is_some_and(|table| table.id == Some(want)) {
                    return true;
                }
                inner = table;
            }
            false
        };
        let found: Vec<Pos> = doc.para_paths(story).into_iter().filter(within).map(|path| Pos::new(story, path, 0)).collect();
        if !found.is_empty() {
            return Some(found);
        }
    }
    None
}

/// Where the drawing object, picture or equation numbered `uid` is (the position of its anchor).
fn drawing(doc: &Document, uid: u64) -> Option<Pos> {
    let uid = u32::try_from(uid).ok().filter(|u| *u > 0)?;
    doc.numbered().into_iter().find(|(_, o)| o.tool_uid() == Some(uid)).map(|(pos, _)| pos)
}

impl DocDocument {
    pub(crate) fn state_of(session: &Session) -> Value {
        let identity = |pos: &Pos| {
            let active = session.also_selected.contains(pos)
                || session.math.as_ref().is_some_and(|math| math.at == *pos)
                || (session.sel.anchor == *pos
                    && session.sel.anchor.story == session.sel.focus.story
                    && session.sel.anchor.path == session.sel.focus.path
                    && session.sel.focus.off == session.sel.anchor.off.saturating_add(kition_doc_engine::doc::para::OBJ.len_utf8()));
            json!({
                "paragraph": session.doc.para_at(pos).and_then(|p| p.props.para_id).map(kition_doc_doc::ids::paragraph),
                "object": active.then(|| session.doc.para_at(pos).and_then(|p| p.object_at(pos.off)).and_then(|object| object.tool_uid())).flatten(),
            })
        };
        let selected = |pos: &Pos| json!({ "target": identity(pos), "off": session.doc.pos_to_scalars(pos).off });
        json!({
            "selection": { "anchor": selected(&session.sel.anchor), "focus": selected(&session.sel.focus) },
            "positions": session.sel,
            "also": session.also_selected,
            "pending": session.pending,
            "bodyReturn": session.body_return,
            "goalX": session.goal_x,
            "page": session.page_hint,
            // The editing mode: typing in an equation, a column selection.
            "mode": { "math": session.math, "column": session.column, "columnMode": session.column_mode },
            "identities": {
                "anchor": identity(&session.sel.anchor), "focus": identity(&session.sel.focus),
                "also": session.also_selected.iter().map(identity).collect::<Vec<_>>(),
                "bodyReturn": session.body_return.as_ref().map(identity),
                "math": session.math.as_ref().map(|math| identity(&math.at)),
                "column": session.column.as_ref().map(|column| column.segments.iter().map(|(a, b)| [identity(a), identity(b)]).collect::<Vec<_>>()),
            },
        })
    }

    pub(crate) fn restore_selection_state(&mut self, saved: &Value) -> Result<(), String> {
        let strict = std::mem::take(&mut self.validating_reread);
        let selection_active = saved.get("activeSelection").and_then(Value::as_bool).unwrap_or(false);
        let mut selection: Selection =
            serde_json::from_value(saved.get("positions").cloned().unwrap_or(Value::Null)).map_err(|e| format!("selection: {e}"))?;
        let mut also: Vec<Pos> = serde_json::from_value(saved.get("also").cloned().unwrap_or_else(|| json!([]))).map_err(|e| format!("also: {e}"))?;
        let pending = serde_json::from_value(saved.get("pending").cloned().unwrap_or(Value::Null)).map_err(|e| format!("pending: {e}"))?;
        let mut body_return: Option<Pos> =
            serde_json::from_value(saved.get("bodyReturn").cloned().unwrap_or(Value::Null)).map_err(|e| format!("bodyReturn: {e}"))?;
        let goal_x = saved.get("goalX").and_then(Value::as_f64).map(|x| x as f32);
        let page = saved.get("page").and_then(Value::as_u64).and_then(|p| usize::try_from(p).ok()).unwrap_or(0);
        let mode = saved.get("mode").cloned().unwrap_or(Value::Null);
        let mut math: Option<kition_doc_engine::MathEdit> =
            serde_json::from_value(mode.get("math").cloned().unwrap_or(Value::Null)).map_err(|e| format!("mode.math: {e}"))?;
        let mut column: Option<kition_doc_engine::ColumnBlock> =
            serde_json::from_value(mode.get("column").cloned().unwrap_or(Value::Null)).map_err(|e| format!("mode.column: {e}"))?;
        let column_mode = mode.get("columnMode").and_then(Value::as_bool).unwrap_or(false);
        let doc = self.session.borrow().doc.clone();
        let identities = saved.get("identities").unwrap_or(&Value::Null);
        let named = |name: &str| identities.get(name).unwrap_or(&Value::Null);
        let restore = |pos: &mut Pos, identity: &Value| -> Result<(), String> {
            if let Some(id) = identity.get("paragraph").and_then(Value::as_str) {
                if let Some(at) = paragraph(&doc, id) {
                    *pos = doc.clamp(&Pos { off: pos.off, ..at });
                } else if strict && selection_active {
                    return Err(format!("deleted active paragraph {id}"));
                }
            }
            if let Some(uid) = identity.get("object").and_then(Value::as_u64) {
                if let Some(at) = drawing(&doc, uid) {
                    *pos = at;
                } else if strict && selection_active {
                    return Err(format!("deleted active drawing object {uid}"));
                }
            }
            Ok(())
        };
        restore(&mut selection.anchor, named("anchor"))?;
        restore(&mut selection.focus, named("focus"))?;
        for (i, pos) in also.iter_mut().enumerate() {
            restore(pos, named("also").get(i).unwrap_or(&Value::Null))?;
        }
        if let Some(pos) = &mut body_return {
            restore(pos, named("bodyReturn"))?;
        }
        if let Some(math) = &mut math {
            restore(&mut math.at, named("math"))?;
        }
        if let Some(column) = &mut column {
            column.sel = selection.clone();
            for (i, (a, b)) in column.segments.iter_mut().enumerate() {
                let segment = named("column").get(i).unwrap_or(&Value::Null);
                restore(a, segment.get(0).unwrap_or(&Value::Null))?;
                restore(b, segment.get(1).unwrap_or(&Value::Null))?;
            }
        }
        self.context_on.clear();
        self.context_range = None;
        self.context_named = false;
        self.context_paragraphs = None;
        self.context_selection = None;
        self.selection_active = selection_active;
        if !self.planning {
            // Both set only in an agent's own state, which lasts one call: a state put back after a
            // call (the person's) names neither.
            self.own_clipboard.set_at(saved.get("agentCopied").and_then(Value::as_u64));
            self.agent_selected.set(saved.get("agentSelected").and_then(Value::as_bool).unwrap_or(false));
        }
        let mut session = self.session();
        // What the run deleted is dropped, as an undo would: a position that no longer is falls
        // back to the document's start.
        let doc = session.doc.clone();
        let valid = |p: &Pos| doc.para_at(p).is_some_and(|q| p.off <= q.len());
        let start = Pos::new(StoryRef::Body, kition_doc_engine::doc::Path::top(0), 0);
        session.sel = if valid(&selection.anchor) && valid(&selection.focus) { selection } else { Selection::caret(start) };
        session.also_selected = also.into_iter().filter(|p| valid(p)).collect();
        session.pending = pending;
        session.body_return = body_return.filter(|p| valid(p));
        session.goal_x = goal_x;
        session.page_hint = page;
        // An equation the run deleted is no longer edited; a column selection lasts while the
        // selection is the one it was made with.
        session.math = math.filter(|m| {
            doc.para_at(&m.at).is_some_and(|p| matches!(p.object_at(m.at.off), Some(kition_doc_engine::doc::InlineObject::Equation { .. })))
        });
        session.column = column.filter(|c| c.sel == session.sel && c.segments.iter().all(|(a, b)| valid(a) && valid(b)));
        session.column_mode = column_mode;
        Ok(())
    }

    /// Where part `part` (`{"id": "page:3"}`, `{"id": "para:1F3542F4"}`, `{"id": "table:…"}`,
    /// as `doc_inspect` lists them) starts, and the page (from 0) it is on: the caret goes there,
    /// so a preview shows that page.
    fn part_start(&self, part: &Value) -> Result<(Pos, usize), String> {
        const FORM: &str =
            r#"{"id": "page:<n>"} (a page, from 1), {"id": "para:<8 hex digits>"} or {"id": "table:<8 hex digits>"}, as doc_inspect lists them"#;
        let Some(id) = part.as_object().filter(|members| members.len() == 1).and_then(|members| members.get("id")).and_then(Value::as_str) else {
            return Err(format!("invalid_params: the part is {part}: a Doc part is {FORM}"));
        };
        let layout = self.layout();
        let doc = self.session.borrow().doc.clone();
        if let Some(number) = ids::parse_page(id) {
            let count = layout.pages.len();
            if number > count {
                return Err(format!("invalid_params: the part is page {number}, and the document has {count} pages"));
            }
            // The body's first position on the page.
            let pos =
                layout.hit(number - 1, 0.0, 0.0, StoryRef::Body).unwrap_or_else(|| Pos::new(StoryRef::Body, kition_doc_engine::doc::Path::top(0), 0));
            return Ok((pos, number - 1));
        }
        let pos = if ids::parse_paragraph(id).is_some() {
            paragraph(&doc, id)
        } else if let Some(want) = ids::parse_table(id) {
            doc.body
                .iter()
                .position(|block| matches!(&**block, kition_doc_engine::doc::Block::Table(t) if t.id == Some(want)))
                .map(|index| Pos::new(StoryRef::Body, kition_doc_engine::doc::Path(vec![index as u32, 0, 0, 0]), 0))
        } else {
            return Err(format!("invalid_params: the part is {part}: a Doc part is {FORM}"));
        };
        let pos = pos.ok_or_else(|| format!("invalid_params: the part `{id}` is no paragraph or table of the document"))?;
        let page = layout.page_of(&pos).unwrap_or(0);
        Ok((pos, page))
    }

    pub(crate) fn apply_context(&mut self, context: &CallContext) -> Result<(), String> {
        let part = match &context.part {
            Some(part) => Some(self.part_start(part)?),
            None => None,
        };
        if context.time.is_some() {
            return Err("invalid_params: a Doc document has no time".into());
        }
        self.context_on.clear();
        self.context_range = None;
        self.context_named = false;
        self.context_paragraphs = None;
        self.context_selection = None;
        if let Some((pos, page)) = part {
            let mut session = self.session();
            session.page_hint = page;
            if context.on.is_empty() {
                session.math = None;
                session.column = None;
                session.column_mode = false;
                session.sel = Selection::caret(pos);
                session.also_selected.clear();
            }
        }
        if context.on.is_empty() {
            return Ok(());
        }
        // Everything is checked before anything changes.
        let doc = self.session.borrow().doc.clone();
        if context.on.iter().any(Value::is_object) {
            // A range of one paragraph: selected as `select.range` from `start` to `end` would.
            let [value] = context.on.as_slice() else {
                return Err(format!(
                    "invalid_params: `on` names a range of a paragraph with other items; give a range alone in a step's `on`: {RANGE_FORM}"
                ));
            };
            let (range, at) = on_range(&doc, value).map_err(|e| format!("invalid_params: {e}"))?;
            self.context_on = vec![range.id.clone()];
            self.context_named = true;
            let selection = Selection { anchor: Pos { off: range.start, ..at.clone() }, focus: Pos { off: range.end, ..at } };
            self.context_range = Some(range);
            self.context_selection = Some(selection.clone());
            let mut session = self.session();
            session.math = None;
            session.column = None;
            session.column_mode = false;
            session.sel = selection;
            session.also_selected.clear();
            return Ok(());
        }
        let mut paragraphs: Vec<Pos> = Vec::new();
        let mut tables: Vec<String> = Vec::new();
        for id in &context.on {
            if let Some(text) = id.as_str()
                && let Some(pos) = paragraph(&doc, text)
            {
                paragraphs.push(pos);
                continue;
            }
            // A table is all its cells' paragraphs, for the commands that act on a table whole or
            // on the formatting in it (`aim`).
            if let Some(text) = id.as_str()
                && let Some(cells) = paragraphs_of_table(&doc, text)
            {
                paragraphs.extend(cells);
                tables.push(text.to_owned());
                continue;
            }
            // A drawing object, a picture or an equation is named in the command's own `ids`
            // (`drawing.*`, `image.*`), never in `on`.
            let number = id.as_str().and_then(kition_doc_doc::ids::parse_shape);
            if number.and_then(|uid| drawing(&doc, u64::from(uid))).is_some() {
                return Err(format!(
                    "invalid_params: `on` names {id}, a drawing object: `on` names paragraphs and ranges of a paragraph; give an object in the command's `ids`: [\"{}\"]",
                    id.as_str().map_or_else(|| id.to_string(), str::to_owned)
                ));
            }
            return Err(format!(
                "invalid_params: `{id}` names no paragraph (its id as doc_inspect lists it, `para:` and eight hex digits), no table (`table:` and eight hex digits) and no range of a paragraph ({RANGE_FORM})"
            ));
        }
        paragraphs.sort();
        paragraphs.dedup();
        self.context_on = paragraphs.iter().filter_map(|pos| doc.para_at(pos)?.props.para_id).map(ids::paragraph).collect();
        self.context_named = true;
        let mut session = self.session();
        // A step naming what it acts on is in no editing mode: not typing in an equation, no
        // column selection.
        session.math = None;
        session.column = None;
        session.column_mode = false;
        if paragraphs.first().map(|first| first.story) != paragraphs.last().map(|last| last.story) {
            return Err("invalid_params: `on` names paragraphs of different stories; give one story per step".into());
        }
        let Some(named) = NamedParagraphs::new(&doc, &paragraphs, tables) else { return Ok(()) };
        session.sel = named.selection.clone();
        session.also_selected.clear();
        drop(session);
        self.context_selection = Some(named.selection.clone());
        self.context_paragraphs = Some(named);
        Ok(())
    }
}
