//! Stories: blocks, paragraphs, runs, fields, drawings, tables.

use std::sync::Arc;

/// The `Document::parts` id of a note reference whose note the package does not have: no part is
/// ever given it (`Document::add_part` counts up from 1).
const MISSING_NOTE: u32 = u32::MAX;

use kition_doc_doc::color::Color;
use kition_doc_doc::drawing::{DrawingKind, Fill, Geom, Line};
use kition_doc_doc::fields::is_ref_instr;
use kition_doc_doc::graphic::{Embedded, Graphic, GraphicItem, GraphicKind};
use kition_doc_doc::para::{Anchor, CodeField, Float, FloatAlign, MAX_GROUP_CHILDREN, NoteKind, RelSize, Wrap, WrapPolygon};
use kition_doc_doc::props::{CharProps, ControlMarks, NumChange, PropChange, Rgb, Wrapper};
use kition_doc_doc::table::{CELL_MARGINS, Cell, MAX_COLS, MAX_ROWS, Row, Table};
use kition_doc_doc::{Block, Blocks, InlineObject, MAX_TABLE_DEPTH, Paragraph, PartKind, RevisionKind, Run, WrapperKind, para_block};

use super::Reader;
use super::props::{sectpr, tcpr, trpr};
use crate::marks::{self, element};
use crate::names::MAX_FIELD_DEPTH;
use crate::package::{Rels, rt};
use crate::units::{int, measure};
use crate::xml::El;

/// Most text pieces and objects buffered for one field result.
const MAX_RESULT_ITEMS: usize = 100_000;
/// Levels of subgroups inside a drawing group.
const MAX_GROUP_DEPTH: usize = 8;
/// Deepest text-box-in-text-box nesting.
const MAX_STORY_DEPTH: usize = 4;
/// Longest field code we keep (Zotero's citation codes embed item data as JSON).
const MAX_INSTR: usize = 2 * 1024 * 1024;
/// Longest custom note mark read from the run after its reference (ten characters are allowed).
const MAX_CUSTOM_MARK: usize = 16;
pub(super) const MAX_BOOKMARK_BYTES: usize = 256;

/// Inherited run context (from `w:hyperlink`, `w:ins`, `w:del` and `w:sdt` wrappers).
#[derive(Clone, Default)]
pub struct RunCtx {
    link: Option<String>,
    ins: Option<u32>,
    del: Option<u32>,
    control: Option<ControlMarks>,
    /// The content controls and custom XML elements around the runs, outermost first, with what
    /// else is kept with them ([`crate::marks`]).
    sdt: Vec<Wrapper>,
}

impl RunCtx {
    /// The context of a run with `props`.
    fn of(props: &CharProps) -> RunCtx {
        RunCtx { link: props.link.clone(), ins: props.ins, del: props.del, control: props.control, sdt: props.sdt.clone() }
    }
}

#[derive(PartialEq)]
enum Phase {
    Instr,
    Result,
}

enum Item {
    Text(String),
    Obj(Box<InlineObject>),
}

struct FieldState {
    instr: String,
    phase: Phase,
    spilled: bool,
    buf: Vec<(Item, CharProps)>,
    props: CharProps,
    locked: bool,
    /// Kept as a range field: its result flows into the document as ordinary content between
    /// `FieldStart` and `FieldEnd` markers instead of being buffered.
    range: bool,
    /// The formatting of each piece of `instr`, as read.
    code_runs: Vec<Run>,
    /// Fields nested in the code, over `instr` as read (untrimmed).
    code_fields: Vec<CodeField>,
    /// The markup of each of `code_fields`, from its start to its end.
    nested: Vec<Vec<El>>,
    /// What the field's start holds beside its type: a form field's or an add-in's data.
    start: Vec<El>,
}

impl FieldState {
    /// Appends a piece of the field code in its run's formatting.
    fn push_code(&mut self, text: &str, props: &CharProps) {
        if text.is_empty() {
            return;
        }
        self.instr.push_str(text);
        match self.code_runs.last_mut() {
            Some(r) if r.props == *props => r.len += text.len(),
            _ => self.code_runs.push(Run { len: text.len(), props: props.clone() }),
        }
    }

    /// A field nested in the code: its cached result stands in the code where it was.
    fn push_nested(&mut self, field: &FieldState, instr: String, result: &str) {
        let start = self.instr.len();
        self.push_code(result, &field.props);
        self.code_fields.push(CodeField { start, len: self.instr.len() - start, instr });
        let mut markup = field.code_markup();
        let mut add = |look: &El, e: El| markup.extend([look.clone(), e]);
        let own = look(&field.props);
        if field.phase == Phase::Result {
            add(&own, element("w:fldChar", &[("w:fldCharType", "separate")], Vec::new()));
            // Its result, one text for the words that look alike.
            let mut texts: Vec<(&CharProps, String)> = Vec::new();
            for (item, props) in &field.buf {
                let text = match item {
                    Item::Text(text) => text.as_str(),
                    Item::Obj(object) => object.plain_text(),
                };
                match texts.last_mut() {
                    Some((of, before)) if *of == props => before.push_str(text),
                    _ => texts.push((props, text.to_owned())),
                }
            }
            for (props, text) in texts.into_iter().filter(|(_, text)| !text.is_empty()) {
                add(&look(props), text_element("w:t", &text));
            }
        }
        add(&own, element("w:fldChar", &[("w:fldCharType", "end")], Vec::new()));
        self.nested.push(markup);
    }

    /// The field from its start to the end of its code, one element a run, each after its formatting
    /// (`w:rPr`).
    fn code_markup(&self) -> Vec<El> {
        let kind = ("w:fldCharType", "begin");
        let begin = if self.locked {
            element("w:fldChar", &[kind, ("w:fldLock", "1")], self.start.clone())
        } else {
            element("w:fldChar", &[kind], self.start.clone())
        };
        let mut out = vec![look(&self.props), begin];
        let text = |out: &mut Vec<El>, from: usize, to: usize| {
            let mut at = 0;
            for run in &self.code_runs {
                let end = at + run.len;
                if let Some(piece) = self.instr.get(at.max(from)..end.min(to)).filter(|piece| !piece.is_empty()) {
                    out.extend([look(&run.props), text_element("w:instrText", piece)]);
                }
                at = end;
            }
        };
        let mut at = 0;
        for (f, markup) in self.code_fields.iter().zip(&self.nested) {
            text(&mut out, at, f.start);
            out.extend(markup.iter().cloned());
            at = f.start + f.len;
        }
        text(&mut out, at, self.instr.len());
        out
    }

    /// The markup to keep with the field ([`WrapperKind::Field`]): what its start holds, or its whole
    /// code where that says more than the field does without it: a field nested in it with formatting,
    /// data or a lock of its own, one that shows nothing at an end of the code, and for a range field any
    /// nested field and any formatting. With
    /// `looks`, before each element that has not the field's formatting its own (`w:rPr`).
    fn mark(&self, looks: bool) -> Option<El> {
        let (_, runs, fields) = self.code();
        let formatted = !runs.is_empty();
        if self.nested.is_empty() && !(self.range && formatted) {
            return (!self.start.is_empty()).then(|| element("w:fldChar", &[("w:fldCharType", "begin")], self.start.clone()));
        }
        let own = look(&self.props);
        // Nothing is said of one that a field with this code alone is not written with.
        let plain = |markup: &Vec<El>| {
            let begins = markup.iter().filter(|e| e.attr("w:fldCharType") == Some("begin")).count();
            let start = markup.iter().find(|e| e.name == "w:fldChar");
            begins == 1 && start.is_some_and(|e| e.kids.is_empty() && e.attrs.len() == 1) && markup.iter().all(|e| e.name != "w:rPr" || *e == own)
        };
        // One at the end of the code that shows nothing has its place in this markup alone.
        let placed = fields.len() == self.code_fields.len();
        if self.range || formatted || !placed || !self.nested.iter().all(plain) {
            let mut code = self.code_markup();
            code.retain(|e| e.name != "w:rPr" || (looks && *e != own));
            return Some(element("w:r", &[], code));
        }
        (!self.start.is_empty()).then(|| element("w:fldChar", &[("w:fldCharType", "begin")], self.start.clone()))
    }

    /// The trimmed field code, its runs (none when the whole code has the field's formatting)
    /// and the fields nested in it.
    fn code(&self) -> (String, Vec<Run>, Vec<CodeField>) {
        let code = self.instr.trim();
        let from = self.instr.len() - self.instr.trim_start().len();
        let mut to = from + code.len();
        // A rule can end with a field whose cached result is empty. Keep
        // the space that separates it from the preceding argument.
        if let Some(last) = self.code_fields.last()
            && code.split_whitespace().next().is_some_and(|name| matches!(name.to_ascii_uppercase().as_str(), "IF" | "SKIPIF" | "NEXTIF"))
        {
            to = to.max(last.start + last.len);
        }
        let code = &self.instr[from..to];
        let code_fields = self
            .code_fields
            .iter()
            .filter(|f| f.start >= from && f.start + f.len <= to)
            .map(|f| CodeField { start: f.start - from, len: f.len, instr: f.instr.clone() })
            .collect();
        let mut runs = Vec::new();
        let mut at = 0usize;
        for r in &self.code_runs {
            let (a, b) = (at.max(from), (at + r.len).min(to));
            at += r.len;
            if a < b {
                runs.push(Run { len: b - a, props: r.props.clone() });
            }
        }
        if runs.iter().all(|r| r.props == self.props) {
            runs.clear();
        }
        (code.to_string(), runs, code_fields)
    }
}

/// The formatting `props` as its element (`w:rPr`).
fn look(props: &CharProps) -> El {
    let mut w = crate::xml::W::new();
    crate::write::rpr(&mut w, props);
    let spaces: String = crate::xml::NAMESPACES.iter().map(|(prefix, uri)| format!(" xmlns:{prefix}=\"{uri}\"")).collect();
    let run = [format!("<w:r{spaces}>").into_bytes(), w.into_bytes(), b"</w:r>".to_vec()].concat();
    crate::xml::parse(&run).ok().and_then(|run| run.child("w:rPr").cloned()).unwrap_or_else(|| element("w:rPr", &[], Vec::new()))
}

/// Fields kept as ranges: those whose result is formatted text in its own right, often several
/// paragraphs (citation managers' `ADDIN` fields: Zotero, Mendeley, EndNote), and hyperlinks,
/// whose result keeps its runs' formatting (Word's Hyperlink style) and wraps like text.
fn is_range_instr(instr: &str) -> bool {
    let code = instr.trim_start();
    let keyword =
        |k: &str| code.get(..k.len()).is_some_and(|c| c.eq_ignore_ascii_case(k)) && code[k.len()..].chars().next().is_none_or(char::is_whitespace);
    keyword("ADDIN") || keyword("HYPERLINK")
}

/// Whether a field's result item cannot stand in a field's cached text: a picture, a drawing, an
/// equation, a note's mark, text with a phonetic guide. Such a result is content of its own.
fn needs_place(item: &Item, props: &CharProps, reference: bool) -> bool {
    match item {
        Item::Text(_) => marks::id_of(&props.sdt, WrapperKind::Ruby).is_some(),
        Item::Obj(o) if o.is_field_end() || matches!(**o, InlineObject::Field { .. }) => reference,
        Item::Obj(o) => !o.is_marker(),
    }
}

/// Whether `instr` is an `EQ` field's, which is drawn from its code.
fn is_eq(instr: &str) -> bool {
    instr.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("EQ"))
}

/// A `w:t` or `w:instrText` element named `name` with `text`.
fn text_element(name: &str, text: &str) -> El {
    El { name: name.into(), attrs: vec![("xml:space".into(), "preserve".into())], kids: vec![crate::xml::Node::Text(text.into())] }
}

/// The field that buffers content now: the innermost one that isn't a range field, unless it
/// has spilled (then content goes straight into the paragraph).
fn sink(sc: &mut StoryCtx) -> Option<&mut FieldState> {
    match sc.fields.iter_mut().rev().find(|f| !f.range) {
        Some(f) if !f.spilled => Some(f),
        _ => None,
    }
}

/// A note reference of the run being read: its kind, its note's part id, and the custom mark that
/// follows it where it has one.
type PendingNote = (NoteKind, u32, Option<String>);

/// Per-story parsing state (fields may span paragraphs; block-level markers wait for the next
/// paragraph).
#[derive(Default)]
pub struct StoryCtx {
    fields: Vec<FieldState>,
    ignored_begins: usize,
    pending: Vec<InlineObject>,
    /// Text-box nesting depth.
    pub story_depth: usize,
    /// A note reference with a custom mark whose mark is not in its own run: the next run's text
    /// is the mark (as some writers save it).
    custom_note: Option<(NoteKind, u32, CharProps)>,
    /// The paragraph read last is the frame of a drop cap, which begins the next one.
    framed: bool,
}

/// Paragraph content under construction.
#[derive(Default)]
struct PB {
    text: String,
    runs: Vec<Run>,
    objects: Vec<InlineObject>,
    /// Whether another piece of the current source run has already been emitted.
    in_run: bool,
}

impl PB {
    fn push_text(&mut self, s: &str, props: &CharProps) {
        if s.is_empty() {
            return;
        }
        self.text.push_str(s);
        self.push_run(s.len(), props);
    }
    fn push_obj(&mut self, o: InlineObject, props: &CharProps) {
        self.text.push(kition_doc_doc::para::OBJ);
        self.objects.push(o);
        self.push_run(kition_doc_doc::para::OBJ.len_utf8(), props);
    }
    /// Give the last object, when it is `o` and ends the text, formatting `props`.
    fn restyle_last(&mut self, o: &InlineObject, props: &CharProps) {
        let len = kition_doc_doc::para::OBJ.len_utf8();
        if self.objects.last() != Some(o) || !self.text.ends_with(kition_doc_doc::para::OBJ) {
            return;
        }
        let Some(last) = self.runs.last_mut().filter(|r| r.len >= len) else { return };
        if last.props == *props {
            return;
        }
        last.len -= len;
        if last.len == 0 {
            self.runs.pop();
        }
        self.push_run(len, props);
    }
    fn push_run(&mut self, len: usize, props: &CharProps) {
        match self.runs.last_mut() {
            Some(r) if r.props.can_merge(props) || (self.in_run && r.props == *props) => r.len += len,
            _ => self.runs.push(Run { len, props: props.clone() }),
        }
        self.in_run = true;
    }
}

/// Clean text from `w:t`: drop characters with special meaning in the model and control
/// characters XML producers shouldn't have put there.
fn clean_text(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            '\n' | '\r' => Some(' '),
            '\t' => Some('\t'),
            kition_doc_doc::para::OBJ => None,
            c if (c as u32) < 0x20 => None,
            c => Some(c),
        })
        .collect()
}

/// How deep the elements of a story are read: as deep as a file may have them. A table counts as four, one
/// more than the elements it is made of ([`Reader::read_table`]).
const MAX_READ_DEPTH: usize = crate::xml::MAX_DEPTH + MAX_TABLE_DEPTH;

/// How many tables are inside `e`, at any depth (the parser bounds it).
fn tables_in(e: &El) -> usize {
    e.els()
        .map(|c| match c.name.as_str() {
            "mc:AlternateContent" => children_of_choice(c).map_or(0, tables_in),
            name => usize::from(name == "w:tbl") + tables_in(c),
        })
        .sum()
}

fn children_of_choice(ac: &El) -> Option<&El> {
    // Prefer a Choice whose requirements we understand; else the Fallback; else any Choice.
    const KNOWN: &[&str] = &["wps", "wpg", "w14", "w15", "wp14", "a14", "w16se", "w16cid", "w16", "w16cex", "w16sdtdh", "v"];
    let ok = |c: &El| c.attr("Requires").unwrap_or("").split_whitespace().all(|r| KNOWN.contains(&r));
    ac.children("mc:Choice").find(|c| ok(c)).or_else(|| ac.child("mc:Fallback")).or_else(|| ac.child("mc:Choice"))
}

impl Reader<'_> {
    /// Read a story's blocks from a container element (`w:body`, `w:hdr`, `w:tc`, `w:txbxContent`…).
    pub fn read_blocks(&mut self, sc: &mut StoryCtx, parent: &El, rels: &Rels, out: &mut Blocks, depth: usize) {
        if depth > MAX_READ_DEPTH {
            return;
        }
        for e in parent.els() {
            match e.name.as_str() {
                "w:p" => self.read_block_para(sc, e, rels, out, depth),
                "w:tbl" if depth / 4 >= MAX_TABLE_DEPTH => self.table_as_text(e, out),
                "w:tbl" => {
                    if let Some(t) = self.read_table(sc, e, rels, depth) {
                        out.push(table_block(t));
                    }
                }
                "w:sdt" => {
                    if let Some(c) = e.child("w:sdtContent") {
                        let before = out.len();
                        self.read_blocks(sc, c, rels, out, depth + 1);
                        // The control itself is kept around what it holds; a table of contents'
                        // control is the writer's own (it writes one around a TOC).
                        if !is_toc_control(e) {
                            self.wrap_blocks(e, out, before);
                        }
                        mark_control(e, out, before);
                    }
                }
                "w:customXml" => {
                    let before = out.len();
                    self.read_blocks(sc, e, rels, out, depth + 1);
                    self.wrap_blocks(e, out, before);
                }
                "w:smartTag" | "w:ins" | "w:moveTo" => self.read_blocks(sc, e, rels, out, depth + 1),
                "mc:AlternateContent" => {
                    if !self.hold_marker(sc, e)
                        && let Some(c) = children_of_choice(e)
                    {
                        self.read_blocks(sc, c, rels, out, depth + 1);
                    }
                }
                "w:bookmarkStart" | "w:bookmarkEnd" | "w:commentRangeStart" | "w:commentRangeEnd" | "w:permStart" | "w:permEnd" => {
                    self.hold_marker(sc, e);
                }
                // Another file's content, brought in where it stands: a paragraph of its own.
                "w:altChunk" => self.chunk_block(e, rels, out),
                _ => {}
            }
        }
    }

    // What is read of one block, in functions of their own that are never put into `read_blocks` and
    // `read_table`: those two call each other once for every table a table is in, `read_blocks` itself
    // once for every element around the blocks, and they hold no more on the stack than they need for that.

    #[inline(never)]
    fn read_block_para(&mut self, sc: &mut StoryCtx, e: &El, rels: &Rels, out: &mut Blocks, depth: usize) {
        let p = self.read_para(sc, e, rels, depth);
        // A framed drop-cap paragraph merges into the paragraph it starts, and into that alone.
        let framed = std::mem::replace(&mut sc.framed, p.props.drop_cap.is_some());
        if framed
            && let Some(Block::Para(prev)) = out.last().map(|b| &**b)
            && prev.props.drop_cap.is_some()
            && prev.section.is_none()
            && prev.text.len() <= 16
            && p.props.drop_cap.is_none()
            && let Some(Block::Para(mut first)) = out.pop().map(|b| (*b).clone())
        {
            let (lines, space, margin) = (first.props.drop_cap, first.props.drop_cap_space, first.props.drop_cap_in_margin);
            let (mut props, mark) = (p.props.clone(), p.mark.clone());
            if first.text.chars().nth(1).is_some() && first.objects.is_empty() {
                first.dropped_word = Some(first.text.as_str().into());
            }
            first.append(p);
            props.drop_cap = lines;
            props.drop_cap_space = space;
            props.drop_cap_in_margin = margin;
            // The paragraph ends in the text's mark, not in one of the letter's size.
            (first.props, first.mark) = (props, mark);
            out.push(para_block(first));
            return;
        }
        out.push(para_block(p));
    }

    /// A table nested deeper than one is kept: a paragraph with its text.
    #[inline(never)]
    fn table_as_text(&mut self, e: &El, out: &mut Blocks) {
        self.flattened.tables += 1 + tables_in(e);
        out.push(para_block(Paragraph::with_text(&clean_text(&e.deep_text()), CharProps::default())));
    }

    /// Holds the marker, or the mark of a template field, that `e` is for the next paragraph. False when
    /// it is none.
    #[inline(never)]
    fn hold_marker(&mut self, sc: &mut StoryCtx, e: &El) -> bool {
        let marker = if e.name == "mc:AlternateContent" { crate::doc_field::mark(e) } else { self.marker(e) };
        let held = marker.is_some();
        sc.pending.extend(marker);
        held
    }

    #[inline(never)]
    fn chunk_block(&mut self, e: &El, rels: &Rels, out: &mut Blocks) {
        if let Some(o) = self.keep_element(e, rels) {
            let mut p = Paragraph::new();
            if p.insert_object(0, o, &CharProps::default()).is_ok() {
                out.push(para_block(p));
            }
        }
    }

    /// At the end of a story (or a table cell): markers left over go to its last paragraph, and
    /// the template fields around several paragraphs are made.
    pub fn flush_pending(&mut self, sc: &mut StoryCtx, out: &mut Blocks) {
        self.put_pending(sc, out);
        crate::doc_field::around_blocks(out, &mut self.next_wrapper);
    }

    fn put_pending(&mut self, sc: &mut StoryCtx, out: &mut Blocks) {
        if sc.pending.is_empty() {
            return;
        }
        if let Some(Block::Para(p)) = out.last_mut().map(Arc::make_mut) {
            for o in sc.pending.drain(..) {
                let props = p.runs.last().map(|r| r.props.clone()).unwrap_or_default();
                p.text.push(kition_doc_doc::para::OBJ);
                p.objects.push(o);
                p.runs.push(Run { len: kition_doc_doc::para::OBJ.len_utf8(), props });
            }
            p.normalize();
        }
        sc.pending.clear();
    }

    fn marker(&mut self, e: &El) -> Option<InlineObject> {
        let id = e.attr("w:id").unwrap_or("").to_string();
        match e.name.as_str() {
            "w:bookmarkStart" => {
                let name = e.attr("w:name").unwrap_or("").to_string();
                if name.is_empty() || name.len() > MAX_BOOKMARK_BYTES {
                    return None;
                }
                self.bookmarks.insert(id, name.clone());
                Some(InlineObject::BookmarkStart { name })
            }
            "w:bookmarkEnd" => self.bookmarks.get(&id).map(|n| InlineObject::BookmarkEnd { name: n.clone() }),
            "w:commentRangeStart" => self.comment_id(&id).map(|id| InlineObject::CommentStart { id }),
            "w:commentRangeEnd" => {
                let cid = self.comment_id(&id)?;
                self.comments_ended.insert(cid);
                Some(InlineObject::CommentEnd { id: cid })
            }
            // The ends of a range some people may edit, kept as they are.
            "w:permStart" | "w:permEnd" => Some(InlineObject::Opaque { format: "docx".into(), xml: marks::markup(e)?, text: String::new() }),
            _ => None,
        }
    }

    /// `e` as a wrapper kept with content ([`WrapperKind`]). `None` when it is too long to keep.
    fn mark(&mut self, e: &El) -> Option<Wrapper> {
        let Some(xml) = marks::markup(e) else {
            log::warn!("docx: a {} too large to keep", e.name);
            return None;
        };
        Some(self.kept_mark(xml))
    }

    fn kept_mark(&mut self, xml: String) -> Wrapper {
        self.next_wrapper = self.next_wrapper.saturating_add(1);
        Wrapper::kept(self.next_wrapper, xml)
    }

    fn comment_id(&mut self, file_id: &str) -> Option<u32> {
        let id = self.comment_map.get(file_id).copied();
        self.lost_comments |= id.is_none();
        id
    }

    fn read_para(&mut self, sc: &mut StoryCtx, e: &El, rels: &Rels, depth: usize) -> Paragraph {
        let mut pb = PB::default();
        let mut para = Paragraph::new();
        for o in std::mem::take(&mut sc.pending) {
            pb.push_obj(o, &CharProps::default());
        }
        if let Some(ppr) = e.child("w:pPr") {
            let (props, mark) = self.pc.ppr(ppr);
            para.props = props;
            para.mark = mark;
            let chars = super::props::IndentChars::of(ppr);
            if !chars.is_empty() {
                let size = self.doc.styles.resolve_char(para.props.style.as_deref(), &para.mark).size;
                chars.apply(&mut para.props, size);
            }
            // A tracked paragraph mark (ECMA-376 §17.13.5.16 / §17.13.5.15): `w:ins` / `w:del`
            // in the mark's `w:rPr`.
            if let Some(rpr) = ppr.child("w:rPr") {
                for k in rpr.els() {
                    match k.name.as_str() {
                        "w:ins" | "w:moveTo" => para.mark.ins = Some(self.revision(RevisionKind::Insert, k)),
                        "w:del" | "w:moveFrom" => para.mark.del = Some(self.revision(RevisionKind::Delete, k)),
                        _ => {}
                    }
                }
                para.mark.fmt_change = self.rpr_change(rpr);
            }
            // Tracked formatting changes (§17.13.5.29, §17.13.5.19): the paragraph properties
            // before the change, and a change of the list numbering.
            if let Some(ch) = ppr.child("w:pPrChange") {
                let old = ch.child("w:pPr").map(|o| self.pc.ppr(o).0.formatting()).unwrap_or_default();
                para.props.fmt_change = PropChange::boxed(self.revision(RevisionKind::Format, ch), old);
            }
            if para.props.numbering.is_some()
                && let Some(ch) = ppr.child("w:numPr").and_then(|n| n.child("w:numberingChange"))
            {
                let original = ch.attr("w:original").unwrap_or("").chars().take(256).collect();
                para.props.num_change = Some(Box::new(NumChange { rev: self.revision(RevisionKind::Format, ch), original }));
            }
            if let Some(s) = ppr.child("w:sectPr") {
                para.section = Some(Box::new(self.read_section(s, rels)));
                if let Some(w) = marks::section(s).and_then(|kept| self.mark(&kept)) {
                    para.wrap.push(w);
                }
            }
        }
        para.props.para_id = e.attr("w14:paraId").and_then(super::para_id);
        let ctx = RunCtx::default();
        self.read_inline_children(sc, &mut pb, e, rels, &ctx, depth + 1);
        self.flush_custom_note(sc, &mut pb);
        self.spill_fields(sc, &mut pb);
        para.text = pb.text;
        para.runs = pb.runs;
        para.objects = pb.objects;
        para.normalize();
        crate::doc_field::in_paragraph(&mut para, &mut self.next_wrapper);
        para
    }

    /// A tracked run formatting change in `rpr` (`w:rPrChange`, §17.13.5.31): the formatting
    /// before it. A change nested inside it is ignored.
    fn rpr_change(&mut self, rpr: &El) -> Option<Box<PropChange<CharProps>>> {
        let ch = rpr.child("w:rPrChange")?;
        let old = ch.child("w:rPr").map(|o| self.pc.rpr(o).formatting()).unwrap_or_default();
        PropChange::boxed(self.revision(RevisionKind::Format, ch), old)
    }

    pub fn read_section(&mut self, s: &El, rels: &Rels) -> kition_doc_doc::SectionProps {
        let (mut sp, refs) = sectpr(&self.pc, s);
        // §17.13.5.32: the section's properties before a tracked change (no header references).
        if let Some(ch) = s.child("w:sectPrChange") {
            let old = ch.child("w:sectPr").map(|o| sectpr(&self.pc, o).0).unwrap_or_default();
            sp.fmt_change = PropChange::boxed(self.revision(RevisionKind::Format, ch), old);
        }
        for r in refs {
            let Some(rel) = rels.by_id(&r.rid) else { continue };
            if rel.external {
                continue;
            }
            let target = rel.target.clone();
            let Some(id) = self.load_header_footer(&target, r.footer) else { continue };
            let set = if r.footer { &mut sp.footers } else { &mut sp.headers };
            match r.kind.as_str() {
                "first" => set.first = Some(id),
                "even" => set.even = Some(id),
                _ => set.default = Some(id),
            }
        }
        sp
    }

    fn read_inline_children(&mut self, sc: &mut StoryCtx, pb: &mut PB, e: &El, rels: &Rels, ctx: &RunCtx, depth: usize) {
        if depth > MAX_READ_DEPTH {
            return;
        }
        for k in e.els() {
            self.read_inline(sc, pb, k, rels, ctx, depth);
        }
    }

    fn read_inline(&mut self, sc: &mut StoryCtx, pb: &mut PB, k: &El, rels: &Rels, ctx: &RunCtx, depth: usize) {
        if k.name != "w:r" {
            self.flush_custom_note(sc, pb);
        }
        match k.name.as_str() {
            "w:r" => self.read_run(sc, pb, k, rels, ctx, depth),
            "w:hyperlink" | "w:ins" | "w:moveTo" | "w:del" | "w:moveFrom" | "w:customXml" => {
                let inside = self.context_in(k, rels, ctx);
                self.read_inline_children(sc, pb, k, rels, &inside, depth + 1);
            }
            "w:sdt" => {
                if let Some(c) = k.child("w:sdtContent") {
                    let inside = self.context_in(k, rels, ctx);
                    self.read_inline_children(sc, pb, c, rels, &inside, depth + 1);
                }
            }
            "w:fldSimple" => {
                self.begin_simple_field(sc, pb, k, ctx);
                self.read_inline_children(sc, pb, k, rels, ctx, depth + 1);
                self.end_field(sc, pb);
            }
            "w:smartTag" | "w:dir" | "w:bdo" => self.read_inline_children(sc, pb, k, rels, ctx, depth + 1),
            "mc:AlternateContent" => {
                if !self.inline_mark(pb, k, ctx)
                    && let Some(c) = children_of_choice(k)
                {
                    self.read_inline_children(sc, pb, c, rels, ctx, depth + 1);
                }
            }
            _ => self.read_inline_item(sc, pb, k, rels, ctx, depth),
        }
    }

    // What is read of one element in a paragraph, in functions of their own that are never put into
    // `read_inline`, `read_run` and `read_run_child`: those call each other once for every element an
    // element is in, and hold no more on the stack than they need for that.

    /// The context of the runs in the element `k` (a hyperlink, a tracked change, a content control or
    /// a custom XML element) that stands in `ctx`.
    #[inline(never)]
    fn context_in(&mut self, k: &El, rels: &Rels, ctx: &RunCtx) -> Box<RunCtx> {
        let mut c = Box::new(ctx.clone());
        match k.name.as_str() {
            "w:hyperlink" => {
                let url = k.attr("r:id").and_then(|id| rels.by_id(id)).map(|r| r.target.clone());
                let anchor = k.attr("w:anchor").filter(|a| !a.is_empty());
                c.link = match (url, anchor) {
                    (Some(u), Some(a)) => Some(format!("{u}#{a}")),
                    (Some(u), None) => Some(u),
                    (None, Some(a)) => Some(format!("#{a}")),
                    (None, None) => ctx.link.clone(),
                };
                if let Some(link) = c.link.as_deref()
                    && let Some(w) = marks::hyperlink(k, link).and_then(|kept| self.mark(&kept))
                {
                    c.sdt.push(w);
                }
            }
            "w:ins" | "w:moveTo" => c.ins = Some(self.revision(RevisionKind::Insert, k)),
            "w:del" | "w:moveFrom" => c.del = Some(self.revision(RevisionKind::Delete, k)),
            name => {
                if name == "w:sdt" {
                    c.control = Some(control_marks(k));
                }
                c.sdt.extend(self.wrapper(k));
            }
        }
        c
    }

    /// Opens the field `k` (`w:fldSimple`) and starts its result.
    #[inline(never)]
    fn begin_simple_field(&mut self, sc: &mut StoryCtx, pb: &mut PB, k: &El, ctx: &RunCtx) {
        let instr = k.attr("w:instr").unwrap_or("").to_string();
        let props = k.child("w:r").and_then(|r| r.child("w:rPr")).map(|p| self.run_props(p, ctx)).unwrap_or_else(|| self.run_props_none(ctx));
        self.begin_field(sc, props, instr, k);
        self.separate_field(sc, pb);
    }

    /// Puts the mark of a template field that `k` is, if it is one, into the paragraph.
    #[inline(never)]
    fn inline_mark(&mut self, pb: &mut PB, k: &El, ctx: &RunCtx) -> bool {
        let Some(o) = crate::doc_field::mark(k) else { return false };
        let props = self.run_props_none(ctx);
        pb.push_obj(o, &props);
        true
    }

    /// An element of a paragraph that holds no other content of it.
    #[inline(never)]
    fn read_inline_item(&mut self, sc: &mut StoryCtx, pb: &mut PB, k: &El, rels: &Rels, ctx: &RunCtx, depth: usize) {
        match k.name.as_str() {
            // A drawing some programs put in the paragraph itself, read as in a run of its own.
            "w:drawing" | "w:pict" | "w:object" => {
                let props = self.run_props_none(ctx);
                pb.in_run = false;
                self.read_run_child(sc, pb, k, &props, rels, &mut None, depth + 1);
            }
            "w:bookmarkStart" | "w:bookmarkEnd" | "w:commentRangeStart" | "w:commentRangeEnd" | "w:permStart" | "w:permEnd" => {
                if let Some(o) = self.marker(k) {
                    let props = self.run_props_none(ctx);
                    // Markers go straight into the paragraph (never into a field's cached result).
                    pb.push_obj(o, &props);
                }
            }
            "w:subDoc" => {
                if let Some(o) = self.keep_element(k, rels) {
                    let props = self.run_props_none(ctx);
                    self.emit_obj(sc, pb, o, &props);
                }
            }
            "m:oMath" => {
                let props = self.run_props(&super::math::whole_marks(k), ctx);
                let math = super::math::read_omath(k, Default::default());
                let linear = kition_office_core::math::to_linear(&math.nodes);
                self.emit_obj(sc, pb, InlineObject::Equation { linear, display: false, math, uid: 0 }, &props);
            }
            "m:oMathPara" => {
                let jc = super::math::para_jc(k);
                for m in k.children("m:oMath") {
                    let props = self.run_props(&super::math::whole_marks(m), ctx);
                    let math = super::math::read_omath(m, jc);
                    let linear = kition_office_core::math::to_linear(&math.nodes);
                    self.emit_obj(sc, pb, InlineObject::Equation { linear, display: true, math, uid: 0 }, &props);
                }
            }
            // Some generators write a break directly under the paragraph instead of inside a run.
            "w:br" | "w:cr" => {
                let props = self.run_props_none(ctx);
                self.read_run_child(sc, pb, k, &props, rels, &mut None, depth + 1);
            }
            _ => {}
        }
    }

    fn run_props(&mut self, rpr: &El, ctx: &RunCtx) -> CharProps {
        let mut p = self.pc.rpr(rpr);
        p.link = ctx.link.clone();
        p.ins = ctx.ins;
        p.del = ctx.del;
        p.control = ctx.control;
        p.sdt = ctx.sdt.clone();
        p.fmt_change = self.rpr_change(rpr);
        p
    }
    fn run_props_none(&self, ctx: &RunCtx) -> CharProps {
        CharProps { link: ctx.link.clone(), ins: ctx.ins, del: ctx.del, control: ctx.control, sdt: ctx.sdt.clone(), ..Default::default() }
    }

    /// A content control (`w:sdt`) or custom XML element (`w:customXml`) as the wrapper around
    /// what it holds: the element without its content (with its namespace declarations), with a
    /// fresh id. A content control's properties the model holds are taken out of its `w:sdtPr`
    /// into [`Wrapper::content_control`] ([`crate::control::split`]). `None` past
    /// [`MAX_WRAPPER_XML`] (the content is still read, unwrapped).
    pub(crate) fn wrapper(&mut self, e: &El) -> Option<Wrapper> {
        use crate::xml::Node;
        let sdt = e.name == "w:sdt";
        let props: &[&str] = if sdt { &["w:sdtPr", "w:sdtEndPr"] } else { &["w:customXmlPr"] };
        let mut control = None;
        let mut kids: Vec<Node> = e.kids.iter().filter(|n| matches!(n, Node::El(k) if props.contains(&k.name.as_str()))).cloned().collect();
        if sdt {
            let pr = kids.iter_mut().find_map(|n| match n {
                Node::El(k) if k.name == "w:sdtPr" => Some(k),
                _ => None,
            });
            let c = match pr {
                Some(pr) => {
                    let (kept, c) = crate::control::split(pr);
                    *pr = kept;
                    c
                }
                None => crate::control::split(&El::default()).1,
            };
            control = Some(Box::new(c));
        }
        let xml = super::embed::standalone_xml(&El { name: e.name.clone(), attrs: e.attrs.clone(), kids }).unwrap_or_default();
        if xml.is_empty() || xml.len() > MAX_WRAPPER_XML {
            log::warn!("docx: a {} too large to keep; its content is kept without it", e.name);
            return None;
        }
        self.next_wrapper = self.next_wrapper.saturating_add(1);
        Some(Wrapper { id: self.next_wrapper, xml, content_control: control })
    }

    /// Puts the wrapper `e` around the blocks read into `out` from `from` on (outermost first).
    #[inline(never)]
    fn wrap_blocks(&mut self, e: &El, out: &mut Blocks, from: usize) {
        if out.len() <= from {
            return;
        }
        let Some(w) = self.wrapper(e) else { return };
        for b in out.iter_mut().skip(from) {
            match Arc::make_mut(b) {
                Block::Para(p) => p.wrap.insert(0, w.clone()),
                Block::Table(t) => t.wrap.insert(0, w.clone()),
            }
        }
    }

    fn read_run(&mut self, sc: &mut StoryCtx, pb: &mut PB, r: &El, rels: &Rels, ctx: &RunCtx, depth: usize) {
        let Some(props) = self.run_start(sc, pb, r, ctx) else { return };
        let mut note = None;
        for k in r.els() {
            self.read_run_child(sc, pb, k, &props, rels, &mut note, depth + 1);
        }
        self.run_end(sc, pb, note, props);
    }

    /// The formatting of the run `r`. `None` when the run is the custom mark of the note reference just
    /// before it, which it goes with.
    #[inline(never)]
    fn run_start(&mut self, sc: &mut StoryCtx, pb: &mut PB, r: &El, ctx: &RunCtx) -> Option<Box<CharProps>> {
        // The custom mark of the reference just before: this run's text, when it holds only text.
        if let Some((kind, id, props)) = sc.custom_note.take() {
            let mut mark = String::new();
            let only_text = r.els().all(|k| match k.name.as_str() {
                "w:rPr" => true,
                "w:t" => {
                    mark.push_str(&clean_text(&k.text()));
                    true
                }
                _ => false,
            });
            if only_text && !mark.is_empty() && mark.chars().count() <= MAX_CUSTOM_MARK {
                self.emit_obj(sc, pb, InlineObject::NoteRef { kind, id, custom: mark }, &props);
                return None;
            }
            self.emit_obj(sc, pb, InlineObject::NoteRef { kind, id, custom: String::new() }, &props);
        }
        pb.in_run = false;
        Some(Box::new(match r.child("w:rPr") {
            Some(p) => self.run_props(p, ctx),
            None => self.run_props_none(ctx),
        }))
    }

    /// The note reference `note` a run with `props` ends with.
    #[inline(never)]
    fn run_end(&mut self, sc: &mut StoryCtx, pb: &mut PB, note: Option<PendingNote>, props: Box<CharProps>) {
        match note {
            // Its mark follows in the next run.
            Some((kind, id, Some(custom))) if custom.is_empty() => sc.custom_note = Some((kind, id, *props)),
            Some((kind, id, custom)) => self.emit_obj(sc, pb, InlineObject::NoteRef { kind, id, custom: custom.unwrap_or_default() }, &props),
            None => {}
        }
    }

    /// A custom-marked note reference still waiting for its mark: without one, it is numbered.
    #[inline(never)]
    fn flush_custom_note(&mut self, sc: &mut StoryCtx, pb: &mut PB) {
        if let Some((kind, id, props)) = sc.custom_note.take() {
            self.emit_obj(sc, pb, InlineObject::NoteRef { kind, id, custom: String::new() }, &props);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn read_run_child(
        &mut self,
        sc: &mut StoryCtx,
        pb: &mut PB,
        k: &El,
        props: &CharProps,
        rels: &Rels,
        note: &mut Option<PendingNote>,
        depth: usize,
    ) {
        if depth > MAX_READ_DEPTH || self.goes_with_note(sc, pb, k, props, note) {
            return;
        }
        match k.name.as_str() {
            "w:drawing" | "w:pict" | "w:object" => self.run_object(sc, pb, k, props, rels),
            "w:ruby" => {
                // The base text, with the guide over it kept around its runs.
                if let Some(base) = k.child("w:rubyBase") {
                    let (ctx, unformatted) = &*self.ruby_context(k, props);
                    for r in base.els() {
                        if r.name == "w:r" && r.child("w:rPr").is_none() {
                            for c in r.els() {
                                self.read_run_child(sc, pb, c, unformatted, rels, note, depth + 1);
                            }
                        } else {
                            self.read_inline(sc, pb, r, rels, ctx, depth + 1);
                        }
                    }
                }
            }
            "mc:AlternateContent" => {
                if !self.run_ink(sc, pb, k, props, rels)
                    && let Some(c) = children_of_choice(k)
                {
                    for x in c.els() {
                        self.read_run_child(sc, pb, x, props, rels, note, depth + 1);
                    }
                }
            }
            _ => self.read_run_item(sc, pb, k, props, note),
        }
    }

    /// What `k` is to the note reference `note` just before it in its run: true when it is the
    /// reference's custom mark. Before anything else the reference goes into the paragraph.
    #[inline(never)]
    fn goes_with_note(&mut self, sc: &mut StoryCtx, pb: &mut PB, k: &El, props: &CharProps, note: &mut Option<PendingNote>) -> bool {
        // A custom footnote mark: the text right after the reference is the mark.
        if let Some((_, _, Some(custom))) = note.as_mut()
            && k.name == "w:t"
        {
            custom.push_str(&clean_text(&k.text()));
            return true;
        }
        if k.name != "w:rPr"
            && let Some((kind, id, custom)) = note.take()
        {
            self.emit_obj(sc, pb, InlineObject::NoteRef { kind, id, custom: custom.unwrap_or_default() }, props);
        }
        false
    }

    /// The contexts of the runs a phonetic guide (`w:ruby`) stands over, in a run with `props`: of those
    /// with formatting of their own, and the formatting of the others.
    #[inline(never)]
    fn ruby_context(&mut self, ruby: &El, props: &CharProps) -> Box<(RunCtx, CharProps)> {
        let mut ctx = RunCtx::of(props);
        ctx.sdt.extend(marks::ruby(ruby).and_then(|guide| self.mark(&guide)));
        let unformatted = CharProps { sdt: ctx.sdt.clone(), ..props.clone() };
        Box::new((ctx, unformatted))
    }

    #[inline(never)]
    fn run_object(&mut self, sc: &mut StoryCtx, pb: &mut PB, k: &El, props: &CharProps, rels: &Rels) {
        let links = self.links.len();
        let object = match k.name.as_str() {
            "w:drawing" => self.read_drawing(sc, k, rels),
            "w:pict" => self.read_pict(sc, k, rels),
            _ => self.read_object(sc, k, rels),
        };
        let links = self.links.split_off(links);
        // What Kition Doc does not model is kept as it was, unseen.
        if let Some(o) = object.or_else(|| self.keep_run(k, rels)) {
            let mut props = props.clone();
            props.sdt.extend(links);
            self.emit_obj(sc, pb, o, &props);
        }
    }

    /// Puts the ink that `k` holds, if it does, into the paragraph.
    #[inline(never)]
    fn run_ink(&mut self, sc: &mut StoryCtx, pb: &mut PB, k: &El, props: &CharProps, rels: &Rels) -> bool {
        let Some(o) = self.read_ink(sc, k, rels) else { return false };
        self.emit_obj(sc, pb, o, props);
        true
    }

    /// An element of a run that holds no other content of it.
    #[inline(never)]
    fn read_run_item(&mut self, sc: &mut StoryCtx, pb: &mut PB, k: &El, props: &CharProps, note: &mut Option<PendingNote>) {
        match k.name.as_str() {
            "w:t" | "w:delText" => {
                let t = clean_text(&k.text());
                self.emit_text(sc, pb, &t, props);
            }
            "w:instrText" | "w:delInstrText" => {
                if let Some(f) = sc.fields.last_mut()
                    && f.phase == Phase::Instr
                    && !f.spilled
                {
                    let text = k.text();
                    if self.code_fits(f, &text) {
                        f.push_code(&text, props);
                    }
                }
            }
            "w:tab" | "w:ptab" => self.emit_text(sc, pb, "\t", props),
            "w:br" => {
                let c = match k.attr("w:type") {
                    Some("page") => "\u{000C}",
                    Some("column") => "\u{000E}",
                    _ => "\n",
                };
                self.emit_text(sc, pb, c, props);
            }
            "w:cr" => self.emit_text(sc, pb, "\n", props),
            "w:noBreakHyphen" => self.emit_text(sc, pb, "\u{2011}", props),
            "w:softHyphen" => self.emit_text(sc, pb, "\u{00AD}", props),
            "w:sym" => {
                let ch = k.attr("w:char").and_then(|h| u32::from_str_radix(h.trim(), 16).ok()).and_then(char::from_u32).filter(|c| *c as u32 >= 0x20);
                if let Some(ch) = ch {
                    let mut p = props.clone();
                    if let Some(f) = k.attr("w:font").filter(|f| !f.is_empty()) {
                        p.font = Some(f.to_string());
                    }
                    self.emit_text(sc, pb, &ch.to_string(), &p);
                }
            }
            "w:fldChar" => match k.attr("w:fldCharType") {
                Some("begin") => self.begin_field(sc, props.clone(), String::new(), k),
                Some("separate") => self.separate_field(sc, pb),
                Some("end") => self.end_field(sc, pb),
                _ => {}
            },
            "w:footnoteReference" | "w:endnoteReference" => {
                let foot = k.name == "w:footnoteReference";
                let fid = k.attr("w:id").and_then(int).unwrap_or(i64::MIN);
                let map = if foot { &self.footnotes } else { &self.endnotes };
                // A reference whose note the package does not have keeps its mark,
                // pointing at a part id no part has (`MISSING_NOTE`), so the check reports it.
                let id = map.get(&fid).copied().unwrap_or(MISSING_NOTE);
                let kind = if foot { NoteKind::Footnote } else { NoteKind::Endnote };
                let custom = on_off_attr(k, "w:customMarkFollows").then(String::new);
                *note = Some((kind, id, custom));
            }
            // The note's own number at the start of its text: a reference to the note being read.
            "w:footnoteRef" | "w:endnoteRef" => {
                let kind = if k.name == "w:footnoteRef" { NoteKind::Footnote } else { NoteKind::Endnote };
                if let Some((nk, id)) = self.current_note
                    && nk == kind
                {
                    *note = Some((kind, id, None));
                }
            }
            "w:commentReference" => {
                if let Some(cid) = k.attr("w:id").and_then(|i| self.comment_id(i)) {
                    if self.comments_ended.insert(cid) {
                        pb.push_obj(InlineObject::CommentEnd { id: cid }, props);
                    } else {
                        // The range ended just before: the end takes the reference run's formatting.
                        pb.restyle_last(&InlineObject::CommentEnd { id: cid }, props);
                    }
                }
            }
            "w:pgNum" => self.emit_obj(
                sc,
                pb,
                InlineObject::Field { instr: "PAGE".into(), result: String::new(), locked: false, code_runs: Vec::new(), code_fields: Vec::new() },
                props,
            ),
            _ => {}
        }
    }

    /// Ink (a `wordprocessingInk` drawing holding a `w14:contentPart`), which Kition Doc does not
    /// draw: shown as the picture of its VML fallback, and the whole alternate content kept (with
    /// the ink part and the picture) so saving writes the ink back.
    fn read_ink(&mut self, sc: &mut StoryCtx, ac: &El, rels: &Rels) -> Option<InlineObject> {
        let ink = |c: &El| {
            c.child("w:drawing").and_then(|d| d.find("a:graphicData")).and_then(|g| g.attr("uri")).is_some_and(|u| u.ends_with("/wordprocessingInk"))
        };
        if !ac.children("mc:Choice").any(ink) {
            return None;
        }
        let pict = ac.child("mc:Fallback")?.child("w:pict")?;
        let mut o = self.read_vml(sc, pict, rels)?;
        let InlineObject::Image { ole, .. } = &mut o else { return None };
        *ole = self.keep_embedded_showing(ac, rels, &[], vml_image_id(pict));
        Some(o)
    }

    // ---- fields ----

    /// A code can span runs and include the results of other fields.
    fn code_fits(&mut self, field: &FieldState, text: &str) -> bool {
        if field.instr.len() + text.len() <= MAX_INSTR {
            return true;
        }
        self.limit("a field code", MAX_INSTR, "bytes");
        false
    }

    /// A field starting with `start` (its `w:fldChar`, or a `w:fldSimple`).
    fn begin_field(&mut self, sc: &mut StoryCtx, props: CharProps, instr: String, start: &El) {
        if sc.fields.len() >= MAX_FIELD_DEPTH || sc.ignored_begins > 0 {
            sc.ignored_begins += 1;
            self.flattened.fields += 1;
            return;
        }
        // Fields nested deeper than the cap are ignored (their content flows to the enclosing field).
        let mut f = FieldState {
            instr: String::new(),
            phase: Phase::Instr,
            spilled: false,
            buf: Vec::new(),
            props,
            locked: on_off_attr(start, "w:fldLock"),
            range: false,
            code_runs: Vec::new(),
            code_fields: Vec::new(),
            nested: Vec::new(),
            start: start
                .els()
                .filter(|e| matches!(e.name.as_str(), "w:ffData" | "w:fldData" | "w:numberingChange") && marks::plain(e))
                .cloned()
                .collect(),
        };
        let props = f.props.clone();
        if self.code_fits(&f, &instr) {
            f.push_code(&instr, &props);
        }
        sc.fields.push(f);
    }

    /// Whether the field below the innermost one is still collecting its code (a field nested
    /// in another's code contributes text to that code, never content).
    fn parent_in_instr(sc: &StoryCtx) -> bool {
        let n = sc.fields.len();
        n >= 2 && sc.fields.get(n - 2).is_some_and(|p| !p.spilled && !p.range && p.phase == Phase::Instr)
    }

    /// `separate`: the code is complete; a range field starts its result here.
    fn separate_field(&mut self, sc: &mut StoryCtx, pb: &mut PB) {
        if sc.ignored_begins > 0 {
            return;
        }
        let nested_in_instr = Self::parent_in_instr(sc);
        let Some(f) = sc.fields.last_mut() else { return };
        if f.range {
            return;
        }
        f.phase = Phase::Result;
        if !f.spilled && !nested_in_instr && is_range_instr(&f.instr) {
            f.range = true;
            let obj = InlineObject::FieldStart { instr: f.instr.trim().to_string(), locked: f.locked };
            let (props, _) = self.field_props(f);
            self.emit_obj(sc, pb, obj, &props);
        }
    }

    /// The formatting a field's object takes, with the markup kept with it, and whether that could be
    /// kept: markup that is too long is without the formatting of its parts, or there is none.
    fn field_props(&mut self, f: &FieldState) -> (CharProps, bool) {
        let mut props = f.props.clone();
        let Some(whole) = f.mark(true) else { return (props, true) };
        // A range has no other place for fields inside its code. Keep them with the
        // opening marker, up to the size allowed for the part itself.
        let kept = if f.range && !f.nested.is_empty() && is_ref_instr(&f.instr) {
            marks::markup_up_to(&whole, crate::package::MAX_PART as usize).map(|xml| self.kept_mark(xml))
        } else {
            self.mark(&whole).or_else(|| self.mark(&f.mark(false)?))
        };
        let is_kept = kept.is_some();
        props.sdt.extend(kept);
        (props, is_kept)
    }

    fn end_field(&mut self, sc: &mut StoryCtx, pb: &mut PB) {
        if sc.ignored_begins > 0 {
            sc.ignored_begins -= 1;
            return;
        }
        let nested_in_instr = Self::parent_in_instr(sc);
        let Some(mut f) = sc.fields.pop() else { return };
        if f.range {
            self.emit_obj(sc, pb, InlineObject::FieldEnd, &f.props);
            return;
        }
        if f.spilled {
            return;
        }
        if f.phase == Phase::Instr && !nested_in_instr && is_range_instr(&f.instr) {
            // A range field with no result yet.
            f.range = true;
        }
        // A result holding a picture or another object stays content of its own, between the
        // field's ends.
        let reference = is_ref_instr(&f.instr);
        if !nested_in_instr && !is_eq(&f.instr) && f.buf.iter().any(|(item, props)| needs_place(item, props, reference)) {
            f.range = true;
        }
        if f.range {
            let (props, _) = self.field_props(&f);
            self.emit_obj(sc, pb, InlineObject::FieldStart { instr: f.instr.trim().to_string(), locked: f.locked }, &props);
            for (item, props) in std::mem::take(&mut f.buf) {
                match item {
                    Item::Text(t) => self.emit_text(sc, pb, &t, &props),
                    Item::Obj(o) => self.emit_obj(sc, pb, *o, &props),
                }
            }
            self.emit_obj(sc, pb, InlineObject::FieldEnd, &f.props);
            return;
        }
        let mut result = String::new();
        for (it, _) in &f.buf {
            match it {
                Item::Text(t) => result.push_str(t),
                Item::Obj(o) => result.push_str(o.plain_text()),
            }
        }
        let (instr, code_runs, code_fields) = f.code();
        if let Some(parent) = sc.fields.last_mut()
            && !parent.spilled
            && parent.phase == Phase::Instr
        {
            if self.code_fits(parent, &result) {
                parent.push_nested(&f, instr, &result);
            }
            return;
        }
        let obj = InlineObject::Field { instr, result, locked: f.locked, code_runs, code_fields };
        let (props, _) = self.field_props(&f);
        self.emit_obj(sc, pb, obj, &props);
    }

    /// At a paragraph end, open fields can't keep buffering: emit them (empty result) and
    /// let the rest of their result flow as ordinary text. A `REF` to a bookmark that runs over
    /// paragraphs stays around all of its result instead, as a range field.
    fn spill_fields(&mut self, sc: &mut StoryCtx, pb: &mut PB) {
        for f in sc.fields.iter_mut() {
            if f.spilled || f.range {
                continue;
            }
            f.spilled = true;
            let (instr, code_runs, code_fields) = f.code();
            // The fields in its code are in the markup kept with its start ([`FieldState::mark`]).
            f.range = f.phase == Phase::Result && is_ref_instr(&instr);
            let (mut props, kept) = self.field_props(f);
            if f.range && !kept {
                // Too much is in its code to be kept beside it: a field that holds its own code.
                f.range = false;
                props = self.field_props(f).0;
            }
            let obj = if f.range {
                InlineObject::FieldStart { instr, locked: f.locked }
            } else {
                InlineObject::Field { instr, result: String::new(), locked: f.locked, code_runs, code_fields }
            };
            pb.push_obj(obj, &props);
            for (it, p) in f.buf.drain(..) {
                match it {
                    Item::Text(t) => pb.push_text(&t, &p),
                    Item::Obj(o) => pb.push_obj(*o, &p),
                }
            }
        }
    }

    fn buffer_result(&mut self, f: &mut FieldState, props: &CharProps, item: impl FnOnce() -> Item) {
        if f.phase == Phase::Result {
            if f.buf.len() >= MAX_RESULT_ITEMS {
                self.limit("a field result", MAX_RESULT_ITEMS, "items");
            } else {
                f.buf.push((item(), props.clone()));
            }
        }
    }

    fn emit_text(&mut self, sc: &mut StoryCtx, pb: &mut PB, s: &str, props: &CharProps) {
        match sink(sc) {
            Some(f) => self.buffer_result(f, props, || Item::Text(s.to_string())),
            _ => pb.push_text(s, props),
        }
    }

    fn emit_obj(&mut self, sc: &mut StoryCtx, pb: &mut PB, o: InlineObject, props: &CharProps) {
        match sink(sc) {
            Some(f) => self.buffer_result(f, props, || Item::Obj(Box::new(o))),
            _ => pb.push_obj(o, props),
        }
    }

    // ---- drawings ----

    fn read_drawing(&mut self, sc: &mut StoryCtx, d: &El, rels: &Rels) -> Option<InlineObject> {
        let (c, anchored) = match d.child("wp:inline") {
            Some(c) => (c, false),
            None => (d.child("wp:anchor")?, true),
        };
        let ext = c.child("wp:extent");
        let dim = |n: &str| ext.and_then(|e| e.attr(n)).and_then(|v| measure(v, 12_700.0)).unwrap_or(0.0).clamp(0.0, crate::units::MAX_LEN_PT);
        let (w, h) = (dim("cx"), dim("cy"));
        let alt = c.child("wp:docPr").and_then(|p| p.attr("descr").filter(|s| !s.is_empty()).or_else(|| p.attr("title"))).unwrap_or("").to_string();
        let mut float = if anchored { anchor_float(c) } else { Float::default() };
        if let Some(e) = c.child("wp:effectExtent") {
            for (slot, n) in float.effect.iter_mut().zip(["l", "t", "r", "b"]) {
                // Negative for a rotated object narrower than its frame; settled below.
                *slot = e.attr(n).and_then(|v| measure(v, 12_700.0)).unwrap_or(0.0).clamp(-1584.0, 1584.0);
            }
        }
        let gd = c.child("a:graphic").and_then(|g| g.child("a:graphicData"))?;
        // Checked by URI before the blip search: a diagram's data can hold a blip further down.
        let uri = gd.attr("uri").unwrap_or("");
        let graphic_kind = if uri.ends_with("/chart") {
            Some(GraphicKind::Chart)
        } else if uri.ends_with("/diagram") {
            Some(GraphicKind::Diagram)
        } else {
            None
        };
        if let Some(kind) = graphic_kind {
            // Kept so saving writes the chart or diagram back: the frame around it is written
            // from the object's (possibly moved or resized) size and position.
            let extra: Vec<String> = match kind {
                GraphicKind::Chart => Vec::new(),
                GraphicKind::Diagram => self.diagram_drawing_rel(gd, rels).into_iter().collect(),
            };
            let source = c.child("a:graphic").and_then(|g| self.keep_embedded(g, rels, &extra));
            // A chart's drawing id is its id in the document (DR2), as for shapes.
            let uid = if kind == GraphicKind::Chart {
                c.child("wp:docPr").and_then(|p| p.attr("id")).and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0)
            } else {
                0
            };
            let graphic = self.graphic(kind, gd, rels, w, h, source, uid);
            float.effect = float.effect.map(|e| e.max(0.0));
            return Some(InlineObject::Graphic { w, h, alt, float, graphic });
        }
        let mut obj = if let Some(g) = gd.child("wpg:wgp") {
            self.read_group(sc, g, rels, w, h, float)?
        } else if find_outside_text(gd, "a:blip", 0).is_some() {
            self.read_pic(gd, rels, w, h, alt, float)?
        } else {
            let wsp = gd.find("wps:wsp")?;
            let mut obj = self.read_wsp(sc, wsp, rels, w, h, float);
            // Only the outer drawing carries the name identifying Kition Doc ink.
            if let Some(tool) = c.child("wp:docPr").and_then(|p| p.attr("name")).and_then(ink_tool) {
                self.make_ink(&mut obj, tool);
            }
            obj
        };
        // The drawing's id is the shape's id in the document (DR2), when it is a number.
        // A picture's too (its tool id).
        if let InlineObject::Shape { uid, .. } | InlineObject::Group { uid, .. } | InlineObject::Image { uid, .. } = &mut obj {
            *uid = c.child("wp:docPr").and_then(|p| p.attr("id")).and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0);
        }
        // Word's effect extent also covers a rotated object's overhang; the model keeps that
        // apart (it follows from the angle), so take it back out.
        if let Some(f) = obj.float_mut() {
            let (px, py) = f.spin_overhang(w, h);
            for (e, p) in f.effect.iter_mut().zip([px, py, px, py]) {
                // Less than an EMU, the file's unit, is what rounding left of an overhang.
                let room = *e - p;
                *e = if room >= 1.0 / 12_700.0 { room.min(1584.0) } else { 0.0 };
            }
        }
        Some(obj)
    }

    /// The chart or smart graphic in an `a:graphicData`, as items in points from its top-left
    /// corner. Charts are drawn from their cached data, smart graphics from the drawing Word
    /// stores beside them. Built once per part and size; once the file's graphic budget is spent,
    /// later ones are empty.
    /// `uid`: the object's id in the document (a chart's drawing id), part of what is shared.
    #[allow(clippy::too_many_arguments)]
    fn graphic(&mut self, kind: GraphicKind, gd: &El, rels: &Rels, w: f32, h: f32, source: Option<Arc<Embedded>>, uid: u32) -> Arc<Graphic> {
        let part = match kind {
            GraphicKind::Chart => gd.child("c:chart").and_then(|c| c.attr("r:id")).and_then(|id| super::part_of(rels, id, rt::CHART)),
            GraphicKind::Diagram => self.diagram_part(gd, rels),
        };
        let Some(path) = part else { return Arc::new(Graphic { kind, items: Vec::new(), w, h, source, uid, ..Default::default() }) };
        let key = (kind, path, w.to_bits(), h.to_bits(), uid);
        if let Some(g) = self.graphics.get(&key) {
            return g.clone();
        }
        let (data, layout) = match kind {
            GraphicKind::Chart => (None, None),
            GraphicKind::Diagram => (self.diagram_data(gd, rels), self.diagram_layout(gd, rels)),
        };
        // A chart's data and formatting, as the shared stored chart (its part stays kept).
        let chart = match kind {
            GraphicKind::Chart => self.pkg.get(&key.1).and_then(|b| super::stored_chart(&String::from_utf8_lossy(b))).map(Box::new),
            GraphicKind::Diagram => None,
        };
        let items = if self.graphic_budget == 0 {
            Vec::new()
        } else {
            self.graphic_items(kind, &key.1, data.as_deref(), layout.as_deref(), chart.as_deref(), w, h)
        };
        self.graphic_budget = self.graphic_budget.saturating_sub(graphic_work(&items));
        let g = Arc::new(Graphic { kind, items, w, h, source, uid, chart });
        self.graphics.insert(key, g.clone());
        g
    }

    /// The items of the chart part or diagram drawing part at `path` (`data` and `layout`: a
    /// diagram's data model and layout definition parts; `chart`: a chart's stored chart, read
    /// from that part).
    #[allow(clippy::too_many_arguments)]
    fn graphic_items(
        &mut self,
        kind: GraphicKind,
        path: &str,
        data: Option<&str>,
        layout: Option<&str>,
        chart: Option<&kition_office_core::stored::Chart>,
        w: f32,
        h: f32,
    ) -> Vec<GraphicItem> {
        match kind {
            GraphicKind::Chart => match self.graphic_part(path) {
                Some(space) => {
                    let rels = self.pkg.rels(path);
                    let own = rels.by_type(crate::package::rt::THEME_OVERRIDE).filter(|r| !r.external).and_then(|r| self.pkg.get(&r.target));
                    super::chart::chart_items(&space, chart, &super::chart_colors(&self.doc, own), w, h)
                }
                None => Vec::new(),
            },
            GraphicKind::Diagram => self.diagram_drawing(path, data, layout, w, h),
        }
    }

    /// A picture: the first `a:blip` in `pic` and its crop.
    fn read_pic(&mut self, pic: &El, rels: &Rels, w: f32, h: f32, alt: String, mut float: Float) -> Option<InlineObject> {
        let blip = pic.find("a:blip")?;
        float.set_spin(xfrm_spin(pic.find("pic:spPr")));
        // A picture whose image part is missing from the package, or that names no image (as such a
        // picture is written back), keeps its frame, under a media name the document does not hold,
        // so the check reports the missing image. So does a picture that is only linked to: its
        // address is kept with it, and what is there is not read.
        let external = |id: &str| rels.by_id(id).filter(|rel| rel.external).map(|rel| rel.target.clone());
        let link = blip.attr("r:link").and_then(external).or_else(|| blip.attr("r:embed").and_then(external));
        let file = |target: &str| target.rsplit(['/', '\\']).next().unwrap_or_default().to_string();
        let media = match blip.attr("r:embed").filter(|id| external(id).is_none()) {
            Some(embed) => match self.media_for(rels, embed) {
                Some(media) => media,
                None => {
                    let rel = rels.by_id(embed)?;
                    self.missing_media(&file(&rel.target))
                }
            },
            None => match &link {
                Some(target) => self.missing_media(&file(target)),
                None => self.missing_media(pic.find("pic:cNvPr").and_then(|props| props.attr("name")).unwrap_or_default()),
            },
        };
        if let Some(target) = &link {
            let w = self.mark(&element("a:blip", &[("r:embed", &media), ("r:link", target)], Vec::new()));
            self.links.extend(w);
        }
        let mut crop = kition_doc_doc::drawing::NO_CROP;
        if let Some(sr) = pic.find("a:srcRect") {
            for (slot, n) in crop.iter_mut().zip(["l", "t", "r", "b"]) {
                if let Some(v) = sr.attr(n).and_then(int) {
                    *slot = kition_doc_doc::drawing::quant::fraction((v as f64 / 100_000.0).clamp(-1.0, 1.0));
                }
            }
        }
        // The outline it is cut to (a rectangle when it names none).
        let sppr = pic.find("pic:spPr");
        let geometry = sppr.and_then(|s| s.child("a:prstGeom")).and_then(super::dml::preset).unwrap_or_else(kition_doc_doc::drawing::rect);
        // Its line (none without a paint; 0.75 pt when the width isn't given) and effects.
        let stroke = sppr.and_then(|s| s.child("a:ln")).map(super::dml::line).filter(painted).map_or_else(Line::default, |mut l| {
            l.width = Some(l.width.unwrap_or(0.75).clamp(0.0, 100.0));
            l
        });
        let effects =
            sppr.and_then(|s| s.child("a:effectLst")).map(|l| kition_doc_doc::effects::sanitized(&super::dml::effects(l))).unwrap_or_default();
        let adjust = super::dml::picture_adjust(blip);
        Some(InlineObject::Image { stroke, effects, geometry, media, w, h, alt, float, crop, ole: None, adjust, uid: 0 })
    }

    /// A `wpg:wgp` group (`w` × `h`): its pictures, shapes and text boxes, nested groups
    /// flattened into it. `None` when it has no member we can show.
    fn read_group(&mut self, sc: &mut StoryCtx, g: &El, rels: &Rels, w: f32, h: f32, mut float: Float) -> Option<InlineObject> {
        let x = group_xfrm(g.child("wpg:grpSpPr"));
        float.set_spin(xfrm_spin(g.child("wpg:grpSpPr")));
        // The members' space; without `a:chExt` (or in a direction it has no size, as a group of
        // level lines) it is the group's own size.
        let (cw, ch) = x.ch_ext.unwrap_or((0.0, 0.0));
        let ch_w = if cw > 0.0 { cw } else { w.max(1.0) };
        let ch_h = if ch > 0.0 { ch } else { h.max(1.0) };
        let (cx, cy) = x.ch_off.unwrap_or((0.0, 0.0));
        let mut children = Vec::new();
        self.group_members(sc, g, rels, (-cx, -cy, 1.0, 1.0), 0, &mut children);
        if children.is_empty() {
            return None;
        }
        Some(InlineObject::Group { w, h, float, ch_w, ch_h, children, uid: 0 })
    }

    /// The members of group `g` into `out`, mapped into the outermost group's space by `t`
    /// (x0, y0, sx, sy: outer = x0 + inner × sx).
    fn group_members(
        &mut self,
        sc: &mut StoryCtx,
        g: &El,
        rels: &Rels,
        t: (f32, f32, f32, f32),
        depth: usize,
        out: &mut Vec<kition_doc_doc::para::GroupChild>,
    ) {
        let (x0, y0, sx, sy) = t;
        for e in g.els() {
            if self.content_limit.is_some() {
                return;
            }
            let e = match e.name.as_str() {
                "mc:AlternateContent" => match children_of_choice(e).and_then(|c| c.els().next()) {
                    Some(c) => c,
                    None => continue,
                },
                _ => e,
            };
            let x = match e.name.as_str() {
                "wps:wsp" => group_xfrm(e.child("wps:spPr")),
                "pic:pic" => group_xfrm(e.child("pic:spPr")),
                "wpg:grpSp" => group_xfrm(e.child("wpg:grpSpPr")),
                // A chart or smart graphic in the group: its frame has its own `wpg:xfrm`.
                "wpg:graphicFrame" => xfrm_of(e.child("wpg:xfrm")),
                _ => continue,
            };
            let ((ox, oy), (ew, eh)) = (x.off, x.ext);
            if e.name == "wpg:grpSp" {
                if depth >= MAX_GROUP_DEPTH {
                    self.limit("a drawing group", MAX_GROUP_DEPTH, "levels of subgroups");
                    return;
                }
                // Its members' space maps onto its own box.
                let (cox, coy) = x.ch_off.unwrap_or((0.0, 0.0));
                let (cw, ch) = x.ch_ext.filter(|(cw, ch)| *cw > 0.0 && *ch > 0.0).unwrap_or((ew.max(1.0), eh.max(1.0)));
                let (kx, ky) = (ew / cw, eh / ch);
                let nt = (x0 + (ox - cox * kx) * sx, y0 + (oy - coy * ky) * sy, sx * kx, sy * ky);
                let spin = xfrm_spin(e.child("wpg:grpSpPr"));
                if spin.is_identity() {
                    self.group_members(sc, e, rels, nt, depth + 1, out);
                    continue;
                }
                // A turned or flipped group inside the group turns and flips its members about
                // its centre: each moves there and takes the turn on top of its own.
                let mut inner = Vec::new();
                self.group_members(sc, e, rels, nt, depth + 1, &mut inner);
                let (gx, gy) = (x0 + (ox + ew / 2.0) * sx, y0 + (oy + eh / 2.0) * sy);
                if out.len() + inner.len() > MAX_GROUP_CHILDREN {
                    self.limit("a drawing group", MAX_GROUP_CHILDREN, "members");
                    return;
                }
                for mut c in inner {
                    if let Some((w, h, _)) = c.obj.frame() {
                        let (cx, cy) = spin.apply(gx, gy, c.x + w / 2.0, c.y + h / 2.0);
                        (c.x, c.y) = (cx - w / 2.0, cy - h / 2.0);
                    }
                    if let Some(f) = c.obj.float_mut() {
                        f.set_spin(f.spin().within(spin));
                    }
                    out.push(c);
                }
                continue;
            }
            let max = crate::units::MAX_LEN_PT;
            let fit = |v: f32, lo: f32| kition_doc_geom::finite(v).clamp(lo, max);
            let (w, h) = (fit(ew * sx, 0.0), fit(eh * sy, 0.0));
            let obj = if e.name == "pic:pic" {
                let named = e.find("pic:cNvPr");
                let alt = named.and_then(|p| p.attr("descr")).unwrap_or("").to_string();
                let id = named.and_then(|p| p.attr("id")).and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0);
                self.read_pic(e, rels, w, h, alt, Float::default()).map(|mut obj| {
                    obj.set_tool_uid(id);
                    obj
                })
            } else if e.name == "wpg:graphicFrame" {
                self.group_graphic(e, rels, w, h)
            } else {
                let mut obj = self.read_wsp(sc, e, rels, w, h, Float::default());
                // A member's id in the document (DR2), as a shape on its own has.
                if let InlineObject::Shape { uid, .. } = &mut obj {
                    *uid = e.child("wps:cNvPr").and_then(|p| p.attr("id")).and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0);
                }
                Some(obj)
            };
            if let Some(obj) = obj {
                if out.len() >= MAX_GROUP_CHILDREN {
                    self.limit("a drawing group", MAX_GROUP_CHILDREN, "members");
                    return;
                }
                out.push(kition_doc_doc::para::GroupChild { x: fit(x0 + ox * sx, -max), y: fit(y0 + oy * sy, -max), obj });
            }
        }
    }

    /// A chart or smart graphic member of a group (`wpg:graphicFrame`), kept like one in the
    /// text (see `read_drawing`); `None` for other graphic frames.
    fn group_graphic(&mut self, frame: &El, rels: &Rels, w: f32, h: f32) -> Option<InlineObject> {
        let g = frame.child("a:graphic")?;
        let gd = g.child("a:graphicData")?;
        let uri = gd.attr("uri").unwrap_or("");
        let kind = if uri.ends_with("/chart") {
            GraphicKind::Chart
        } else if uri.ends_with("/diagram") {
            GraphicKind::Diagram
        } else {
            return None;
        };
        let extra: Vec<String> = match kind {
            GraphicKind::Chart => Vec::new(),
            GraphicKind::Diagram => self.diagram_drawing_rel(gd, rels).into_iter().collect(),
        };
        let source = self.keep_embedded(g, rels, &extra)?;
        // Without the frame's id: what is drawn is built once for all the frames that show the chart.
        let graphic = self.graphic(kind, gd, rels, w, h, Some(source), 0);
        let alt = frame.child("wpg:cNvPr").and_then(|p| p.attr("descr")).unwrap_or("").to_string();
        Some(InlineObject::Graphic { w, h, alt, float: Float::default(), graphic })
    }

    fn read_wsp(&mut self, sc: &mut StoryCtx, wsp: &El, rels: &Rels, w: f32, h: f32, mut float: Float) -> InlineObject {
        let sppr = wsp.child("wps:spPr");
        float.set_spin(xfrm_spin(sppr));
        let txbx = wsp.child("wps:txbx").and_then(|t| t.child("w:txbxContent"));
        // Its outline: custom paths (the shared reader evaluates their guides and arcs), else its
        // preset, else a rectangle.
        let emu = |pt: f32| f64::from(pt) * 12_700.0;
        let custom = sppr.and_then(|s| s.child("a:custGeom")).map(|cg| kition_office_core::custgeom::read_geom(cg, emu(w), emu(h), || cg.to_xml()));
        let custom = custom.filter(|g| matches!(g, Geom::Custom { paths, .. } if !paths.is_empty()));
        let preset = sppr.and_then(|s| s.child("a:prstGeom")).and_then(super::dml::preset);
        // A text box says so (`txBox`), and a shape that does not is a shape, with or without text. Where
        // the file has no place that would say it, a rectangle holding text is a text box.
        let outlined = preset.as_ref().and_then(Geom::preset_name).is_some_and(|name| name != "rect");
        let is_tb = match wsp.child("wps:cNvSpPr") {
            Some(says) => says.attr("txBox").is_some_and(|v| v == "1" || v == "true"),
            None => txbx.is_some() && !outlined,
        };
        let kind = if custom.is_none() && is_tb { DrawingKind::TextBox } else { DrawingKind::Shape };
        let geometry = custom.or(preset).unwrap_or_else(kition_doc_doc::drawing::rect);
        // What the shape does not say itself comes from its style's theme references (`wps:style`):
        // a shape Word inserts gives its fill, outline and text colour only there.
        let style = wsp.child("wps:style");
        let style_ref = |name: &str| style.and_then(|s| s.child(name)).filter(|r| r.attr("idx").and_then(int).unwrap_or(0) > 0);
        let fill = match sppr.and_then(|s| s.els().find(|f| super::dml::is_fill(f))) {
            Some(f) => super::dml::fill(f).unwrap_or(Fill::None),
            None => style_ref("a:fillRef").and_then(super::dml::color).map_or(Fill::None, Fill::Solid),
        };
        let line_ref = style_ref("a:lnRef");
        // The theme's line widths (Office's: 0.5, 1 and 1.5 points) for a referenced outline.
        let ref_width = line_ref.and_then(|r| r.attr("idx").and_then(int)).map(|idx| match idx {
            1 => 0.5,
            2 => 1.0,
            _ => 1.5,
        });
        let mut stroke = sppr.and_then(|s| s.child("a:ln")).map(super::dml::line).unwrap_or_default();
        if stroke.fill.is_none() {
            stroke.fill = Some(line_ref.and_then(super::dml::color).map_or(Fill::None, Fill::Solid));
        }
        stroke.width = stroke.width.or(ref_width).map(|w| w.clamp(0.0, 100.0));
        let effects =
            sppr.and_then(|s| s.child("a:effectLst")).map(|l| kition_doc_doc::effects::sanitized(&super::dml::effects(l))).unwrap_or_default();
        let theme = &self.doc.theme_colors();
        let text_color = style.and_then(|s| s.child("a:fontRef")).and_then(|r| super::drawing_color::color(r, theme));
        let story = txbx.and_then(|t| {
            if sc.story_depth >= MAX_STORY_DEPTH {
                self.limit("the document", MAX_STORY_DEPTH, "levels of nested text boxes");
                return None;
            }
            Some(self.read_textbox_colored(sc, t, rels, text_color))
        });
        // A connector's ends: other drawings' ids (`wp:docPr@id`, the shapes' `uid`) and sites.
        let ends = wsp.child("wps:cNvCnPr");
        let end = |name: &str| {
            ends.and_then(|c| c.child(name)).and_then(|e| {
                Some((e.attr("id")?.trim().parse::<u32>().ok()?, e.attr("idx").and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(0)))
            })
        };
        let connection = Some(kition_doc_doc::graphic::Connection { start: end("a:stCxn"), end: end("a:endCxn") })
            .filter(|c| c.start.is_some() || c.end.is_some());
        let warp = wsp.child("wps:bodyPr").and_then(|b| b.child("a:prstTxWarp")).and_then(|t| {
            let name = t.attr("prst").filter(|p| *p != "textNoShape" && *p != "textPlain")?;
            let mut adjust = super::dml::adjust_list(t.child("a:avLst"));
            while adjust.len() > 8 {
                adjust.pop_last();
            }
            Some(Geom::Preset { preset: name.to_string(), adjust })
        });
        let body = wsp.child("wps:bodyPr").and_then(text_frame);
        InlineObject::Shape {
            kind,
            w,
            h,
            float,
            story,
            geometry,
            fill,
            stroke,
            effects,
            ink: Vec::new(),
            uid: 0,
            vml: None,
            connection,
            warp,
            text: body,
        }
    }

    /// A shape read from a drawing Kition Doc named as ink of `tool` (`Ink Pen 3`) made an ink
    /// stroke: the points of its custom path in the shape's own points, its line's colour and width
    /// the stroke's. A shape without custom paths stays as it is.
    fn make_ink(&self, obj: &mut InlineObject, tool: kition_doc_doc::drawing::InkTool) {
        let InlineObject::Shape { kind, w, h, geometry, fill, stroke, ink, .. } = obj else { return };
        let Geom::Custom { paths, .. } = &*geometry else { return };
        let Some(path) = paths.first() else { return };
        let (sx, sy) =
            (if path.width > 0.0 { f64::from(*w) / path.width } else { 1.0 }, if path.height > 0.0 { f64::from(*h) / path.height } else { 1.0 });
        let points: Vec<[f64; 3]> = kition_office_core::custgeom::parse_path(&path.d)
            .into_iter()
            .filter(|(c, v)| matches!(c, 'M' | 'L') && v.len() == 2)
            .map(|(_, v)| [v[0] * sx, v[1] * sy, 0.5])
            .collect();
        let palette = self.doc.palette();
        let color = kition_doc_doc::drawing::line_rgb(stroke, &palette).map(|c| kition_office_core::model::Color::rgb(c.into()));
        let width = f64::from(kition_doc_doc::drawing::line_width(stroke));
        *ink = vec![kition_doc_doc::drawing::ink_stroke(tool, color, width, points)];
        *kind = DrawingKind::Ink;
        *geometry = kition_doc_doc::drawing::rect();
        *fill = Fill::None;
        *stroke = Line::default();
    }

    fn read_textbox(&mut self, sc: &StoryCtx, content: &El, rels: &Rels) -> u32 {
        self.read_textbox_colored(sc, content, rels, None)
    }

    /// `read_textbox`, its text in `color` (the shape style's font colour) where neither the text
    /// nor its paragraph style gives one, written then with the text.
    fn read_textbox_colored(&mut self, sc: &StoryCtx, content: &El, rels: &Rels, color: Option<Rgb>) -> u32 {
        let mut inner = StoryCtx { story_depth: sc.story_depth + 1, ..Default::default() };
        let mut blocks = Blocks::new();
        self.read_blocks(&mut inner, content, rels, &mut blocks, 0);
        self.flush_pending(&mut inner, &mut blocks);
        if let Some(c) = color {
            let styles = &self.doc.styles;
            // Whether the style `id` or a style it is based on sets a text colour.
            let colors = |id: &str| {
                let mut at = styles.get(id);
                for _ in 0..16 {
                    let Some(st) = at else { return false };
                    if st.chr.color.is_some() {
                        return true;
                    }
                    at = st.based_on.as_deref().and_then(|b| styles.get(b));
                }
                false
            };
            for block in &mut blocks {
                let Block::Para(p) = Arc::make_mut(block) else { continue };
                if colors(p.props.style.as_deref().unwrap_or("Normal")) {
                    continue;
                }
                for props in p.runs.iter_mut().map(|r| &mut r.props).chain(std::iter::once(&mut p.mark)) {
                    if props.color.is_none() && props.style.is_none() {
                        props.color = Some(c.into());
                    }
                }
            }
        }
        // A story ends with a paragraph (Word adds one after a last table, as writing does).
        if blocks.last().is_none_or(|b| matches!(**b, Block::Table(_))) {
            blocks.push(para_block(Paragraph::new()));
        }
        self.doc.add_part(PartKind::TextBox, blocks)
    }

    /// A legacy VML drawing (`w:pict`). A picture is shown, and written back as the VML it was
    /// (its own markup and parts kept, as for an OLE object); a text box is read into a text box
    /// (its text edited, written back in its VML drawing while that still fits it, else as
    /// DrawingML); a drawing Kition Doc does not model (lines,
    /// rectangles, groups of them) is kept as it was, unseen, and written back.
    fn read_pict(&mut self, sc: &mut StoryCtx, pict: &El, rels: &Rels) -> Option<InlineObject> {
        match self.read_vml(sc, pict, rels) {
            Some(mut o) => {
                match &mut o {
                    InlineObject::Image { ole, .. } => *ole = self.keep_embedded_showing(pict, rels, &[], vml_image_id(pict)),
                    // A text box keeps its drawing without its text (the text is the story's);
                    // Art text keeps its drawing whole (its string is written from the story).
                    InlineObject::Shape { vml, warp, .. } => {
                        let mut shell = pict.clone();
                        if empty_first(&mut shell, "w:txbxContent", 0) {
                            *vml = self.keep_embedded(&shell, rels, &[]);
                        } else if warp.is_some() {
                            *vml = self.keep_embedded(pict, rels, &[]);
                        }
                    }
                    _ => {}
                }
                Some(o)
            }
            None => None,
        }
    }

    /// Legacy VML pictures and text boxes (best effort).
    fn read_vml(&mut self, sc: &mut StoryCtx, pict: &El, rels: &Rels) -> Option<InlineObject> {
        let shape = vml_shape(pict)?;
        let (w, h, float) = vml_frame(shape);
        if let Some(id) = vml_image_id(pict) {
            let media = self.media_for(rels, id)?;
            let alt = shape
                .attr("alt")
                .or_else(|| find_outside_text(shape, "v:imagedata", 0).and_then(|img| img.attr("o:title")))
                .unwrap_or("")
                .to_string();
            let mut img = InlineObject::new_image(&media, w, h);
            if let InlineObject::Image { alt: a, float: f, .. } = &mut img {
                (*a, *f) = (alt, float);
            }
            return Some(img);
        }
        if let Some(t) = shape.find("w:txbxContent") {
            if sc.story_depth >= MAX_STORY_DEPTH {
                // A legacy drawing can still travel with the file as a whole run.
                let kept = self.keep_run(pict, rels);
                if kept.is_none() {
                    self.limit("the document", MAX_STORY_DEPTH, "levels of nested text boxes");
                }
                return kept;
            }
            let story = Some(self.read_textbox(sc, t, rels));
            let (fill, stroke) = vml_look(shape);
            let mut o = InlineObject::new_shape(DrawingKind::TextBox, kition_doc_doc::drawing::rect(), w, h);
            if let InlineObject::Shape { fill: f, stroke: s, float: fl, story: st, .. } = &mut o {
                (*f, *s, *fl, *st) = (fill, stroke, float, story);
            }
            return Some(o);
        }
        self.read_vml_art_text(shape, w, h, float)
    }

    /// A VML art text drawing (`v:textpath`, as text watermarks are): a text box
    /// holding its string in its font and fill colour (at the fill's opacity: a second drawing over it
    /// shows darker where they meet),
    /// stretched to fill the shape as art text's plain text warp is. `None` without a string or a
    /// fill to see.
    fn read_vml_art_text(&mut self, shape: &El, w: f32, h: f32, float: Float) -> Option<InlineObject> {
        let path = shape.child("v:textpath").filter(|t| !t.attr("on").is_some_and(vml_off))?;
        let string: String = path.attr("string")?.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let string = string.trim();
        if string.is_empty() {
            return None;
        }
        let (fill, _, _) = vml_paint(shape);
        let opacity = shape.child("v:fill").and_then(|f| f.attr("opacity")).map_or(1.0, vml_fraction);
        let color = fill.filter(|_| opacity > 0.0).map(|c| Color { alpha: (opacity < 1.0).then_some(opacity), ..c.into() })?;
        let style = path.attr("style").unwrap_or("");
        let font = vml_style(style, "font-family").map(|f| f.trim().trim_matches(|c| c == '"' || c == '\'').to_string()).filter(|f| !f.is_empty());
        let bold = vml_style(style, "font-weight").map(|v| v.eq_ignore_ascii_case("bold") || v.parse::<u32>().is_ok_and(|n| n >= 600));
        let italic = vml_style(style, "font-style").map(|v| v.eq_ignore_ascii_case("italic"));
        // The text is stretched to the shape, so its size only has to keep it on one line.
        let size = (w / string.chars().count().max(1) as f32 * 0.8).clamp(1.0, 12.0);
        let props = CharProps { font: font.clone(), font_ea: font, size: Some(size), bold, italic, color: Some(color), ..Default::default() };
        let mut p = Paragraph::with_text(string, props.clone());
        p.mark = props;
        p.props = kition_doc_doc::props::ParaProps {
            align: Some(kition_doc_doc::props::Align::Center),
            space_before: Some(0.0),
            space_after: Some(0.0),
            line_spacing: Some(kition_doc_doc::props::LineSpacing::Multiple(1.0)),
            snap_to_grid: Some(false),
            ..Default::default()
        };
        let story = self.doc.add_part(PartKind::TextBox, vec![para_block(p)]);
        let mut o = InlineObject::new_shape(DrawingKind::TextBox, kition_doc_doc::drawing::rect(), w, h);
        if let InlineObject::Shape { float: f, story: st, warp, text: body, .. } = &mut o {
            (*f, *st) = (float, Some(story));
            *warp = Some(Geom::preset("textPlain"));
            *body = Some(kition_doc_doc::graphic::TextFrame {
                direction: None,
                vertical_align: kition_doc_doc::graphic::VerticalAlign::Center,
                insets: [0.0; 4],
                ..Default::default()
            });
        }
        Some(o)
    }

    /// An OLE object (`w:object`, ECMA-376 §17.3.3.19): shown as its picture (VML, or a DrawingML
    /// picture in `w:drawing`), and kept whole so saving writes the object back.
    fn read_object(&mut self, sc: &mut StoryCtx, obj: &El, rels: &Rels) -> Option<InlineObject> {
        let mut o = match self.read_vml(sc, obj, rels) {
            Some(o) => o,
            None => {
                let d = obj.child("w:drawing")?;
                self.read_drawing(sc, d, rels)?
            }
        };
        if let InlineObject::Image { ole, .. } = &mut o {
            // Its picture is the image's media file, written once (not carried as a part too).
            *ole = self.keep_embedded_showing(obj, rels, &[], vml_image_id(obj));
        }
        Some(o)
    }

    // ---- tables ----

    #[inline(never)]
    fn read_table(&mut self, sc: &mut StoryCtx, t: &El, rels: &Rels, depth: usize) -> Option<Box<Table>> {
        let mut table = self.table_start(t)?;
        let margins = self.cell_margins(&table);
        let mut rows = Vec::new();
        self.collect_rows(t, &mut Vec::new(), &mut rows);
        if rows.len() > MAX_ROWS {
            self.limit("a table", MAX_ROWS, "rows");
            return None;
        }
        self.drop_unnamed_bands(&mut table, rows.iter().map(|(tr, _)| *tr));
        for (tr, wrap) in rows {
            self.row_start(tr, wrap, &mut table.rows);
            let mut tcs = Vec::new();
            collect(tr, "w:tc", &mut tcs);
            if tcs.len() > MAX_COLS {
                self.limit("a table row", MAX_COLS, "cells");
                return None;
            }
            let Some(cells) = table.rows.last_mut().map(|row| &mut row.cells) else { continue };
            for tc in tcs {
                if !self.cell_start(tc, margins, cells) {
                    continue;
                }
                let mut blocks = Blocks::new();
                self.read_blocks(sc, tc, rels, &mut blocks, depth + 4);
                self.flush_pending(sc, &mut blocks);
                self.cell_mark(tc, &mut blocks);
                if let Some(cell) = cells.last_mut() {
                    cell.blocks = blocks;
                }
            }
            if cells.is_empty() {
                table.rows.pop();
            }
        }
        if table.rows.is_empty() {
            return None;
        }
        if table.grid.is_empty() {
            let cols = table.cols().clamp(1, MAX_COLS);
            table.grid = vec![72.0; cols];
        }
        Some(table)
    }

    /// The table `t` without its rows. `None` when it has too many columns.
    #[inline(never)]
    fn table_start(&mut self, t: &El) -> Option<Box<Table>> {
        let mut table = Box::new(Table::default());
        if let Some(p) = t.child("w:tblPr") {
            table.props = self.pc.tblpr(p);
            if let Some(ch) = p.child("w:tblPrChange") {
                let old = ch.child("w:tblPr").map(|o| self.pc.tblpr(o)).unwrap_or_default();
                table.props.fmt_change = PropChange::boxed(self.revision(RevisionKind::Format, ch), old);
            }
        }
        if let Some(g) = t.child("w:tblGrid") {
            if g.children("w:gridCol").nth(MAX_COLS).is_some() {
                self.limit("a table grid", MAX_COLS, "columns");
                return None;
            }
            table.grid = g.children("w:gridCol").map(|c| crate::units::tw(c, "w:w").unwrap_or(0.0).clamp(0.0, crate::units::MAX_LEN_PT)).collect();
        }
        Some(table)
    }

    /// A table whose rows or cells name the conditional formats they have, none of them a band, shows
    /// no bands, whatever its look allows. One that names none is left as its look has it.
    #[inline(never)]
    fn drop_unnamed_bands<'a>(&self, table: &mut Table, rows: impl ExactSizeIterator<Item = &'a El>) {
        let look = table.props.look;
        if !(look.banded_rows || look.banded_columns) || rows.len() < 2 {
            return;
        }
        let Some(style) = table.props.style.as_deref().and_then(|id| self.doc.styles.table_style(id)).map(|s| s.parts) else { return };
        let plain = CharProps::default();
        let has_rows = style.band_fill.is_some() || style.band_borders.is_some() || style.band_chr != plain;
        let has_columns = style.col_band_fill.is_some() || style.col_band_borders.is_some() || style.col_band_chr != plain;
        if !(has_rows || has_columns) {
            return;
        }
        if let Some((rows, columns)) = super::props::named_bands(rows) {
            table.props.look.banded_rows &= rows || !has_rows;
            table.props.look.banded_columns &= columns || !has_columns;
        }
    }

    /// The margins of `table`'s cells: a cell that sets only some of its own has these on the other sides.
    #[inline(never)]
    fn cell_margins(&self, table: &Table) -> [f32; 4] {
        let style = table.props.style.as_deref().and_then(|id| self.doc.styles.table_style(id));
        table.props.cell_insets.or(style.and_then(|s| s.parts.cell_insets)).unwrap_or(CELL_MARGINS)
    }

    /// Puts the row `tr`, without its cells, after `rows`.
    #[inline(never)]
    fn row_start(&mut self, tr: &El, wrap: Vec<Wrapper>, rows: &mut Vec<Row>) {
        let mut row = Row { props: tr.child("w:trPr").map(trpr).unwrap_or_default(), cells: Vec::new(), wrap };
        if let Some(ch) = tr.child("w:trPr").and_then(|p| p.child("w:trPrChange")) {
            let old = ch.child("w:trPr").map(trpr).unwrap_or_default();
            row.props.fmt_change = PropChange::boxed(self.revision(RevisionKind::Format, ch), old);
        }
        // A tracked insertion or deletion of the row.
        for k in tr.child("w:trPr").into_iter().flat_map(El::els).filter(|k| matches!(k.name.as_str(), "w:ins" | "w:del")) {
            self.revision(if k.name == "w:ins" { RevisionKind::Insert } else { RevisionKind::Delete }, k);
            row.wrap.extend(self.mark(&El { kids: Vec::new(), ..k.clone() }));
        }
        row.props.para_id = tr.attr("w14:paraId").and_then(super::para_id);
        row.props.exceptions = tr.child("w:tblPrEx").map(El::to_xml).filter(|x| x.len() <= crate::write::MAX_KEPT_PROPS);
        rows.push(row);
    }

    /// Puts the cell `tc`, without its content, after `cells`. False when it is merged into the cell
    /// before it.
    #[inline(never)]
    fn cell_start(&mut self, tc: &El, margins: [f32; 4], cells: &mut Vec<Cell>) -> bool {
        let (mut props, hcont) = tc
            .child("w:tcPr")
            .map(|p| tcpr(&self.pc, p, margins))
            .unwrap_or_else(|| (kition_doc_doc::props::CellProps { span: 1, ..Default::default() }, false));
        if let Some(ch) = tc.child("w:tcPr").and_then(|p| p.child("w:tcPrChange")) {
            let old = ch.child("w:tcPr").map(|o| tcpr(&self.pc, o, margins).0).unwrap_or_default();
            props.fmt_change = PropChange::boxed(self.revision(RevisionKind::Format, ch), old);
        }
        if hcont && let Some(prev) = cells.last_mut() {
            prev.props.span = (prev.props.span + props.span.max(1)).min(63);
            // Each of them says how wide it is alone.
            let both = |a: Option<f32>, b: Option<f32>| a.map(|a| a + b.unwrap_or(0.0));
            prev.props.width = both(prev.props.width, props.width);
            prev.props.width_pct = both(prev.props.width_pct, props.width_pct).map(|all| all.min(100.0));
            return false;
        }
        cells.push(Cell { props, blocks: Blocks::new() });
        true
    }

    /// A tracked insertion, deletion or merge of the cell `tc` goes with its first block.
    #[inline(never)]
    fn cell_mark(&mut self, tc: &El, blocks: &mut Blocks) {
        let tracked = tc.child("w:tcPr").and_then(|p| p.els().find(|k| matches!(k.name.as_str(), "w:cellIns" | "w:cellDel" | "w:cellMerge")));
        if let Some(k) = tracked.filter(|k| marks::plain(k)) {
            let kind = match k.name.as_str() {
                "w:cellIns" => RevisionKind::Insert,
                "w:cellDel" => RevisionKind::Delete,
                _ => RevisionKind::Format,
            };
            self.revision(kind, k);
        }
        if let Some(w) = tracked.filter(|k| marks::plain(k)).and_then(|k| self.mark(k)) {
            match blocks.first_mut().map(Arc::make_mut) {
                Some(Block::Para(p)) => p.wrap.push(w),
                Some(Block::Table(t)) => t.wrap.push(w),
                None => {}
            }
        }
    }

    /// Gathers the rows (`w:tr`) of a table, each with the content controls and custom XML
    /// elements it is in (outermost first): a repeating section around rows and its items.
    fn collect_rows<'a>(&mut self, e: &'a El, open: &mut Vec<Wrapper>, out: &mut Vec<(&'a El, Vec<Wrapper>)>) {
        for k in e.els() {
            match k.name.as_str() {
                "w:tr" => out.push((k, open.clone())),
                "w:sdt" | "w:customXml" => {
                    let content = if k.name == "w:sdt" { k.child("w:sdtContent") } else { Some(k) };
                    let Some(content) = content else { continue };
                    let w = self.wrapper(k);
                    let pushed = w.is_some();
                    open.extend(w);
                    self.collect_rows(content, open, out);
                    if pushed {
                        open.pop();
                    }
                }
                _ => {}
            }
        }
    }
}

/// The block of a table that was read ([`Reader::read_blocks`] holds none itself).
#[inline(never)]
fn table_block(t: Box<Table>) -> Arc<Block> {
    Arc::new(Block::Table(*t))
}

/// The start mark of the content control `e` goes with the first of its blocks, those from `before`
/// on, and its end mark with the last, where they are paragraphs.
#[inline(never)]
fn mark_control(e: &El, out: &mut Blocks, before: usize) {
    let marks = control_marks(e);
    if let Some(Block::Para(p)) = out.get_mut(before).map(Arc::make_mut) {
        let start = ControlMarks { start: marks.start, end: None };
        p.props.control = Some(p.props.control.map_or(start, |m| m.with(start)));
    }
    if out.len() > before
        && let Some(Block::Para(p)) = out.last_mut().map(Arc::make_mut)
    {
        let end = ControlMarks { start: None, end: marks.end };
        p.props.control = Some(p.props.control.map_or(end, |m| m.with(end)));
    }
}

/// Gather `name` children, looking through `w:sdt`/`w:customXml` wrappers (the XML itself nests no
/// deeper than [`crate::xml::MAX_DEPTH`]).
fn collect<'a>(e: &'a El, name: &str, out: &mut Vec<&'a El>) {
    for k in e.els() {
        if k.name == name {
            out.push(k);
        } else if k.name == "w:sdt" {
            if let Some(c) = k.child("w:sdtContent") {
                collect(c, name, out);
            }
        } else if k.name == "w:customXml" {
            collect(k, name, out);
        }
    }
}

fn on_off_attr(e: &El, name: &str) -> bool {
    e.attr(name).is_some_and(|v| !matches!(v, "0" | "false" | "off"))
}

/// The bounds of a wrap polygon (`wp:start`, `wp:lineTo`, in 21600ths of the object's frame) as
/// shares of the frame (left, top, right, bottom). `None` without points, or for the whole frame.
/// A wrap polygon's points, as shares of the frame (21600 units); `None` for the whole frame.
fn wrap_polygon(p: &El) -> Option<WrapPolygon> {
    let share = |e: &El, a: &str| e.attr(a).and_then(int).map(|v| (v as f32 / 21_600.0).clamp(-1.0, 2.0));
    let points: Vec<(f32, f32)> = p
        .els()
        .filter(|e| matches!(e.name.as_str(), "wp:start" | "wp:lineTo"))
        .take(10_000)
        .filter_map(|e| share(e, "x").zip(share(e, "y")))
        .collect();
    WrapPolygon::new(&points).filter(|polygon| !polygon.is_frame())
}

fn anchor_float(c: &El) -> Float {
    let mut f = Float {
        wrap: Wrap::Square,
        z: c.attr("relativeHeight").and_then(|v| v.trim().parse::<i64>().ok()),
        keep_apart: c.attr("allowOverlap").is_some_and(|v| matches!(v, "0" | "false" | "off")),
        ..Float::default()
    };
    let behind = on_off_attr(c, "behindDoc");
    // A percentage position (`wp14:pctPosHOffset`) comes as alternate content with an
    // absolute fallback, the position the object was laid out at; the fallback is read.
    let fallback = c.children("mc:AlternateContent").filter_map(|ac| ac.child("mc:Fallback")).flat_map(El::els);
    for k in c.els().chain(fallback) {
        match k.name.as_str() {
            "wp:wrapSquare" => f.wrap = Wrap::Square,
            "wp:wrapTight" | "wp:wrapThrough" => {
                f.wrap = if k.name == "wp:wrapTight" { Wrap::Tight } else { Wrap::Through };
                f.wrap_polygon = k.child("wp:wrapPolygon").and_then(wrap_polygon);
            }
            "wp:wrapTopAndBottom" => f.wrap = Wrap::TopAndBottom,
            "wp14:sizeRelH" => {
                let from = match k.attr("relativeFrom").unwrap_or("") {
                    "page" => Anchor::Page,
                    "leftMargin" => Anchor::LeftMargin,
                    "rightMargin" => Anchor::RightMargin,
                    "insideMargin" => Anchor::InsideMargin,
                    "outsideMargin" => Anchor::OutsideMargin,
                    _ => Anchor::Margin,
                };
                let share = k.child("wp14:pctWidth").and_then(|p| int(p.text().trim())).map(|v| (v as f32 / 100_000.0).clamp(0.0, 10.0));
                f.rel_width = share.filter(|s| *s > 0.0).map(|share| RelSize { from, share });
            }
            "wp:wrapNone" => f.wrap = if behind { Wrap::BehindText } else { Wrap::InFrontOfText },
            "wp:positionH" | "wp:positionV" => {
                let horiz = k.name == "wp:positionH";
                let rel = match (k.attr("relativeFrom").unwrap_or(""), horiz) {
                    ("page", _) => Anchor::Page,
                    ("margin", _) => Anchor::Margin,
                    ("leftMargin", true) => Anchor::LeftMargin,
                    ("rightMargin", true) => Anchor::RightMargin,
                    ("insideMargin", _) => Anchor::InsideMargin,
                    ("outsideMargin", _) => Anchor::OutsideMargin,
                    ("character", true) => Anchor::Character,
                    ("topMargin", false) => Anchor::TopMargin,
                    ("bottomMargin", false) => Anchor::BottomMargin,
                    ("line", false) => Anchor::Line,
                    ("paragraph", false) => Anchor::Paragraph,
                    // Not an area a horizontal position has: the offset counts from the page's edge.
                    ("paragraph" | "line", true) => Anchor::Page,
                    (_, true) => Anchor::Column,
                    (_, false) => Anchor::Paragraph,
                };
                let align = k.child("wp:align").and_then(|a| FloatAlign::from_ooxml(a.text().trim()));
                let off = k.child("wp:posOffset").and_then(|o| measure(&o.text(), 12_700.0)).unwrap_or(0.0);
                if horiz {
                    f.h_rel = rel;
                    f.h_align = align;
                    f.x = off;
                } else {
                    f.v_rel = rel;
                    f.v_align = align;
                    f.y = off;
                }
            }
            _ => {}
        }
    }
    let dist = |n: &str| c.attr(n).and_then(|v| measure(v, 12_700.0)).unwrap_or(0.0).clamp(0.0, 1584.0);
    f.dist = dist("distL").max(dist("distR"));
    f.dist_top = dist("distT");
    f.dist_bottom = dist("distB");
    f
}

/// First descendant named `name` outside text box content (a picture inside a text box is the
/// text's, not the drawing's).
fn find_outside_text<'a>(e: &'a El, name: &str, depth: usize) -> Option<&'a El> {
    if depth > crate::xml::MAX_DEPTH {
        return None;
    }
    e.els().filter(|c| c.name != "w:txbxContent").find_map(|c| if c.name == name { Some(c) } else { find_outside_text(c, name, depth + 1) })
}

/// Empty the first `name` element in `e` (depth first). False when there is none.
fn empty_first(e: &mut El, name: &str, depth: usize) -> bool {
    if depth > crate::xml::MAX_DEPTH {
        return false;
    }
    for k in e.kids.iter_mut() {
        if let crate::xml::Node::El(c) = k {
            if c.name == name {
                c.kids.clear();
                return true;
            }
            if empty_first(c, name, depth + 1) {
                return true;
            }
        }
    }
    false
}

/// Whether a line has a paint to see (a colour, a gradient, a pattern).
fn painted(l: &Line) -> bool {
    matches!(l.fill, Some(Fill::Solid(_) | Fill::Gradient(_) | Fill::Pattern(_)))
}

/// The pen of an ink stroke written by Kition Doc, from its drawing's name (`Ink Pen 3`,
/// `Ink Highlighter 4`).
fn ink_tool(name: &str) -> Option<kition_doc_doc::drawing::InkTool> {
    let mut words = name.split_whitespace();
    if words.next() != Some("Ink") {
        return None;
    }
    words.next().and_then(kition_doc_doc::drawing::ink_tool)
}

/// A VML boolean that is off (`f`, `false`, `0`).
fn vml_off(v: &str) -> bool {
    matches!(v.trim(), "f" | "false" | "0")
}

/// A VML fraction (`opacity`): 65536ths with an `f` suffix, a percentage, or a plain number;
/// within 0 and 1 (1 when it can't be read).
fn vml_fraction(v: &str) -> f64 {
    let v = v.trim();
    let value = if let Some(f) = v.strip_suffix('f') {
        f.trim().parse::<f64>().ok().map(|f| f / 65_536.0)
    } else if let Some(p) = v.strip_suffix('%') {
        p.trim().parse::<f64>().ok().map(|p| p / 100.0)
    } else {
        v.parse::<f64>().ok()
    };
    value.filter(|f| f.is_finite()).map_or(1.0, |f| f.clamp(0.0, 1.0))
}

/// A VML shape's fill, pen colour and pen width (points), as a text box reads them: `filled` /
/// `stroked="f"` or a `v:fill` / `v:stroke` turned off is none; VML's default pen is 0.75 pt and
/// a weight without a unit is in EMU.
pub(crate) fn vml_paint(shape: &El) -> (Option<Rgb>, Option<Rgb>, f32) {
    let on = |attr: &str, child: &str| {
        let off = |v: Option<&str>| v.is_some_and(|v| matches!(v.trim(), "f" | "false" | "0"));
        !off(shape.attr(attr)) && !off(shape.child(child).and_then(|c| c.attr("on")))
    };
    let fill = shape.attr("fillcolor").and_then(Rgb::parse).filter(|_| on("filled", "v:fill"));
    let line = shape.child("v:stroke");
    let stroke = shape
        .attr("strokecolor")
        .or_else(|| line.and_then(|l| l.attr("color")))
        .and_then(Rgb::parse)
        .or_else(|| (shape.attr("stroked").is_some_and(|v| matches!(v.trim(), "t" | "true" | "1")) || line.is_some()).then_some(Rgb::BLACK))
        .filter(|_| on("stroked", "v:stroke"));
    let stroke_width = match stroke {
        Some(_) => shape
            .attr("strokeweight")
            .or_else(|| line.and_then(|l| l.attr("weight")))
            .and_then(|v| measure(v, 12_700.0))
            .unwrap_or(0.75)
            .clamp(0.0, 100.0),
        None => 0.0,
    };
    (fill, stroke, stroke_width)
}

/// A VML shape's fill and pen ([`vml_paint`]) as the shared fill and line.
pub(crate) fn vml_look(shape: &El) -> (Fill, Line) {
    let (fill, stroke, width) = vml_paint(shape);
    let fill = fill.map_or(Fill::None, |c| Fill::Solid(c.into()));
    let line = match stroke {
        Some(c) => kition_doc_doc::drawing::solid_line(c.into(), width),
        None => Line::none(),
    };
    (fill, line)
}

/// The shape a VML drawing (`w:pict`, `w:object`) draws: its first VML element but a shape type.
pub(crate) fn vml_shape(pict: &El) -> Option<&El> {
    pict.els().find(|e| e.name.starts_with("v:") && e.local() != "shapetype")
}

/// The relationship id of the picture a VML drawing shows (an empty `v:imagedata` names none: a
/// text box can carry one).
fn vml_image_id(pict: &El) -> Option<&str> {
    let img = find_outside_text(vml_shape(pict)?, "v:imagedata", 0)?;
    img.attr("r:id").or_else(|| img.attr("r:pict")).filter(|id| !id.is_empty())
}

/// A VML shape's size and placement, from its `style`.
pub(crate) fn vml_frame(shape: &El) -> (f32, f32, Float) {
    let style = shape.attr("style").unwrap_or("");
    let len = |k: &str| vml_style(style, k).and_then(|v| measure(v, 1.0)).unwrap_or(0.0).clamp(0.0, crate::units::MAX_LEN_PT);
    (len("width"), len("height"), vml_float(shape, style))
}

/// The value of property `key` in a VML `style` attribute (CSS declarations; the last one wins).
fn vml_style<'a>(style: &'a str, key: &str) -> Option<&'a str> {
    style.rsplit(';').filter_map(|d| d.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case(key)).map(|(_, v)| v.trim())
}

/// Placement of a VML shape (ECMA-376 Part 4, VML): `position:absolute` in its style makes it
/// float, offset by `left`/`margin-left` and `top`/`margin-top` from the area named by
/// `mso-position-horizontal-relative` / `mso-position-vertical-relative` (unless aligned with
/// `mso-position-horizontal` / `mso-position-vertical`), wrapped as its `w10:wrap` says. Without
/// wrapping (`none`, or no `w10:wrap`) it's in front of the text, or behind it at a negative
/// `z-index`. Anything else stays inline.
fn vml_float(shape: &El, style: &str) -> Float {
    let get = |k: &str| vml_style(style, k);
    if !get("position").is_some_and(|p| p.eq_ignore_ascii_case("absolute")) {
        // Inline: only the turn (an OLE object turned in Kition Doc is saved so).
        let mut f = Float::default();
        f.set_spin(vml_spin(style));
        return f;
    }
    let off = |k: &str| get(k).and_then(|v| measure(v, 1.0)).unwrap_or(0.0);
    let max = crate::units::MAX_LEN_PT;
    let behind = get("z-index").and_then(int).is_some_and(|z| z < 0);
    let wrap = match shape.child("w10:wrap").and_then(|w| w.attr("type")).unwrap_or("none") {
        "square" => Wrap::Square,
        "tight" => Wrap::Tight,
        "through" => Wrap::Through,
        "topAndBottom" => Wrap::TopAndBottom,
        _ if behind => Wrap::BehindText,
        _ => Wrap::InFrontOfText,
    };
    let h_rel = match get("mso-position-horizontal-relative").unwrap_or("text") {
        "page" => Anchor::Page,
        "margin" => Anchor::Margin,
        "char" => Anchor::Character,
        "left-margin-area" => Anchor::LeftMargin,
        "right-margin-area" => Anchor::RightMargin,
        "inner-margin-area" => Anchor::InsideMargin,
        "outer-margin-area" => Anchor::OutsideMargin,
        _ => Anchor::Column,
    };
    let v_rel = match get("mso-position-vertical-relative").unwrap_or("text") {
        "page" => Anchor::Page,
        "margin" => Anchor::Margin,
        "line" => Anchor::Line,
        "top-margin-area" => Anchor::TopMargin,
        "bottom-margin-area" => Anchor::BottomMargin,
        "inner-margin-area" => Anchor::InsideMargin,
        "outer-margin-area" => Anchor::OutsideMargin,
        _ => Anchor::Paragraph,
    };
    let dist = |k: &str| get(k).and_then(|v| measure(v, 1.0)).unwrap_or(0.0).clamp(0.0, 1584.0);
    let mut f = Float {
        wrap,
        h_rel,
        v_rel,
        x: (off("left") + off("margin-left")).clamp(-max, max),
        y: (off("top") + off("margin-top")).clamp(-max, max),
        h_align: get("mso-position-horizontal").and_then(FloatAlign::from_ooxml),
        v_align: get("mso-position-vertical").and_then(FloatAlign::from_ooxml),
        dist: dist("mso-wrap-distance-left").max(dist("mso-wrap-distance-right")),
        dist_top: dist("mso-wrap-distance-top"),
        dist_bottom: dist("mso-wrap-distance-bottom"),
        ..Float::default()
    };
    f.set_spin(vml_spin(style));
    f
}

/// A VML shape's turn: `rotation` in degrees, or 65536ths of one with an `fd` or `f` suffix;
/// `flip`: `x` and/or `y`.
fn vml_spin(style: &str) -> kition_doc_geom::Spin {
    let get = |k: &str| vml_style(style, k);
    let rot = get("rotation").and_then(|v| match v.strip_suffix("fd").or_else(|| v.strip_suffix('f')) {
        Some(fd) => fd.trim().parse::<f32>().ok().map(|f| f / 65_536.0),
        None => v.trim().parse::<f32>().ok(),
    });
    let flip = get("flip").unwrap_or("");
    kition_doc_geom::Spin::new(rot.unwrap_or(0.0), flip.contains('x'), flip.contains('y'))
}

/// What a graphic's items cost to keep and draw: one per item, plus one per path segment.
pub(super) fn graphic_work(items: &[GraphicItem]) -> usize {
    items.iter().map(|it| if let GraphicItem::Path { segs, .. } = it { segs.len() + 1 } else { 1 }).sum()
}

/// A DrawingML `a:xfrm` (ECMA-376 §20.1.7.5/6) in points: offset, extent and, for a group, its
/// members' offset and extent.
struct Xfrm {
    off: (f32, f32),
    ext: (f32, f32),
    ch_off: Option<(f32, f32)>,
    ch_ext: Option<(f32, f32)>,
}

/// The rotation and flips of the `a:xfrm` in shape properties `sppr` (ECMA-376 §20.1.7.6:
/// `rot` in 60000ths of a degree, clockwise; `flipH`, `flipV`). None when missing or junk.
fn xfrm_spin(sppr: Option<&El>) -> kition_doc_geom::Spin {
    let Some(x) = sppr.and_then(|s| s.child("a:xfrm")) else { return kition_doc_geom::Spin::default() };
    let rot = x.attr("rot").and_then(int).map(|v| v.rem_euclid(21_600_000) as f32 / 60_000.0).unwrap_or(0.0);
    kition_doc_geom::Spin::new(rot, on_off_attr(x, "flipH"), on_off_attr(x, "flipV"))
}

/// The `a:xfrm` in shape properties `sppr` (zeros when missing).
fn group_xfrm(sppr: Option<&El>) -> Xfrm {
    xfrm_of(sppr.and_then(|s| s.child("a:xfrm")))
}

/// An `a:xfrm` (or a frame's `wpg:xfrm`) in points.
fn xfrm_of(x: Option<&El>) -> Xfrm {
    let pair = |name: &str, a: &str, b: &str, lim: f32| {
        let e = x.and_then(|x| x.child(name))?;
        let v = |n: &str| e.attr(n).and_then(|v| measure(v, 12_700.0)).map(|v| v.clamp(-lim, lim)).unwrap_or(0.0);
        Some((v(a), v(b)))
    };
    let max = crate::units::MAX_LEN_PT;
    let pos = |p: Option<(f32, f32)>| p.map(|(a, b)| (a.max(0.0), b.max(0.0)));
    Xfrm {
        off: pair("a:off", "x", "y", max).unwrap_or((0.0, 0.0)),
        ext: pos(pair("a:ext", "cx", "cy", max)).unwrap_or((0.0, 0.0)),
        ch_off: pair("a:chOff", "x", "y", max),
        ch_ext: pos(pair("a:chExt", "cx", "cy", max)),
    }
}

/// A shape's text frame from its `wps:bodyPr`: its anchor and margins, `None` when both are the
/// defaults.
fn text_frame(body: &El) -> Option<kition_doc_doc::graphic::TextFrame> {
    use kition_doc_doc::graphic::{TextFrame, VerticalAlign};
    use kition_office_core::stored::TextDirection;
    let anchor = match body.attr("anchor") {
        Some("ctr") => VerticalAlign::Center,
        Some("b") => VerticalAlign::Bottom,
        _ => VerticalAlign::Top,
    };
    let mut insets = TextFrame::DEFAULT_INSETS;
    for (slot, name) in insets.iter_mut().zip(["lIns", "tIns", "rIns", "bIns"]) {
        if let Some(v) = body.attr(name).and_then(|v| measure(v, 12_700.0)) {
            *slot = v.clamp(0.0, 1584.0);
        }
    }
    let direction = match body.attr("vert") {
        Some("vert") => Some(TextDirection::Vertical),
        Some("vert270") => Some(TextDirection::Vertical270),
        Some("eaVert") => Some(TextDirection::EastAsianVertical),
        Some("mongolianVert") => Some(TextDirection::MongolianVertical),
        _ => None,
    };
    let frame =
        TextFrame { vertical_align: anchor, insets, wrap: body.attr("wrap") != Some("none"), resize: body.child("a:spAutoFit").is_some(), direction };
    (frame != TextFrame::default()).then_some(frame)
}

/// Longest wrapper (a content control's or custom XML element's properties) kept.
const MAX_WRAPPER_XML: usize = 256 * 1024;

/// Whether `sdt` is a table of contents' control (`w:docPartGallery` "Table of Contents"), which
/// the writer writes itself around a TOC.
fn is_toc_control(sdt: &El) -> bool {
    sdt.child("w:sdtPr")
        .and_then(|p| p.child("w:docPartObj"))
        .and_then(|d| d.child("w:docPartGallery"))
        .and_then(|g| g.attr("w:val"))
        .is_some_and(|v| v.eq_ignore_ascii_case("Table of Contents"))
}

/// A content control's marks: their font size is `w:sz` in the `w:rPr` of its `w:sdtPr` (start)
/// or `w:sdtEndPr` (end), 0 when not set (the paragraph style's).
fn control_marks(sdt: &El) -> ControlMarks {
    let size = |pr: &str| -> f32 {
        let half = sdt.child(pr).and_then(|p| p.child("w:rPr")).and_then(|r| r.child("w:sz")).and_then(|z| z.attr("w:val"));
        half.and_then(|v| v.parse::<f32>().ok()).filter(|h| h.is_finite() && *h > 0.0).map_or(0.0, |h| (h / 2.0).min(1638.0))
    };
    ControlMarks { start: Some(size("w:sdtPr")), end: Some(size("w:sdtEndPr")) }
}
