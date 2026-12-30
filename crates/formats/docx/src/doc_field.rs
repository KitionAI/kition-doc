//! The named fields a template of another office suite marks its places with (`wpsCustomData:docfieldStart` and
//! `docfieldEnd`): two marks of one `id` around the field's content, in one paragraph or from the
//! start of one paragraph to the end of a later one, each in an `mc:AlternateContent` with no
//! fallback.
//!
//! Such a field is a content control in the model: a [`Wrapper`] around its runs or its paragraphs
//! whose `xml` is the start mark, and whose [`ContentControl`] has the field's name and whether it
//! is read-only, so it is listed and filled in by its name as every field is. Written again, the
//! marks go where the content starts and ends. A field without content keeps its place with an
//! empty object ([`kition_doc_doc::para::empty_place`]). Marks that are no such pair (one alone,
//! two that cross another control, a field across table cells) stay in the text as the file had
//! them.

use std::collections::HashSet;
use std::sync::Arc;

use kition_doc_doc::para::{InlineObject, OBJ, empty_place};
use kition_doc_doc::props::CharProps;
use kition_doc_doc::{Block, Blocks, ContentControl, ControlKind, Document, Paragraph, Wrapper};

use crate::xml::{El, esc};

pub const PREFIX: &str = "wpsCustomData";
pub const NAMESPACE: &str = "http://www.wps.cn/officeDocument/2013/wpsCustomData";
const START: &str = "wpsCustomData:docfieldStart";
const END: &str = "wpsCustomData:docfieldEnd";
const NAME: &str = "docfieldname";
const READ_ONLY: &str = "readonly";
/// The longest mark kept.
const MAX_MARK: usize = 4096;

/// A mark's element with its namespace declared, so it reads on its own.
fn standalone(mark: &El) -> String {
    let xml = mark.to_xml();
    let (name, rest) = xml.split_at(xml.find([' ', '/', '>']).unwrap_or(xml.len()));
    format!("{name} xmlns:{PREFIX}=\"{NAMESPACE}\"{rest}")
}

/// A mark's element as the file has it: in an `mc:AlternateContent` with no fallback. The prefix is
/// declared on the part's root ([`Marks::declaration`]).
fn in_choice(element: &str) -> String {
    format!("<mc:AlternateContent><mc:Choice Requires=\"{PREFIX}\">{element}</mc:Choice></mc:AlternateContent>")
}

/// The mark `ac` (an `mc:AlternateContent`) holds, when it is a field's start or end, as the object
/// that stands in the text until [`in_paragraph`] or [`around_blocks`] makes a field of the pair.
pub fn mark(ac: &El) -> Option<InlineObject> {
    let mut held = ac.child("mc:Choice")?.els();
    let mark = held.next().filter(|m| m.name == START || m.name == END)?;
    if held.next().is_some() || mark.attr("id").is_none() {
        return None;
    }
    let xml = standalone(mark);
    (xml.len() <= MAX_MARK).then(|| InlineObject::Opaque { format: "docx".into(), xml, text: String::new() })
}

/// The element of a mark in the text.
fn element(o: &InlineObject) -> Option<El> {
    match o {
        InlineObject::Opaque { format, xml, .. } if format == "docx" && xml.starts_with("<wpsCustomData:docfield") => {
            crate::xml::parse(xml.as_bytes()).ok()
        }
        _ => None,
    }
}

/// What a mark in the text is written as; `None` for any other object.
pub fn written(o: &InlineObject) -> Option<String> {
    Some(in_choice(&element(o)?.to_xml()))
}

/// The control a start mark opens.
fn wrapper(start: &El, id: u32) -> Wrapper {
    let control = ContentControl {
        name: start.attr(NAME).filter(|n| !n.is_empty()).map(str::to_owned),
        kind: ControlKind::RichText,
        read_only: start.attr(READ_ONLY).is_some_and(|v| v == "1" || v == "true"),
        ..ContentControl::default()
    };
    Wrapper { id, xml: standalone(start), content_control: Some(Box::new(control)) }
}

/// Whether `w` is such a field's.
pub fn is(w: &Wrapper) -> bool {
    w.is_template_field()
}

/// The marks in `p`, by their offsets.
fn marks(p: &Paragraph) -> Vec<(usize, El)> {
    if !p.objects.iter().any(|o| matches!(o, InlineObject::Opaque { .. })) {
        return Vec::new();
    }
    p.object_offsets().into_iter().zip(&p.objects).filter_map(|(at, o)| Some((at, element(o)?))).collect()
}

/// Whether `e` is the end mark of the field `start` starts.
fn ends(start: &El, e: &El) -> bool {
    e.name == END && e.attr("id") == start.attr("id")
}

const LEN: usize = OBJ.len_utf8();
/// The most marks of a paragraph, or of a story, that are paired; past it they stay in the text.
const MAX_MARKS: usize = 4096;

/// Makes a field of each pair of marks in `p`, where the content between them is in the same
/// controls as the marks are (or in controls of its own there). `next` is the last wrapper id given.
pub fn in_paragraph(p: &mut Paragraph, next: &mut u32) {
    let mut found = marks(p);
    if found.len() > MAX_MARKS {
        return;
    }
    // Marks left in the text, before the one looked at.
    let mut left = 0;
    while let Some((a, start)) = found.get(left).cloned() {
        let end = found.iter().enumerate().skip(left + 1).find(|(_, (_, e))| ends(&start, e)).map(|(k, (b, _))| (k, *b));
        let Some((k, b)) = end.filter(|_| start.name == START) else {
            left += 1;
            continue;
        };
        *next = next.saturating_add(1);
        if !field_of(p, a, b, wrapper(&start, *next)) {
            left += 1;
            continue;
        }
        // An empty field's place takes the start mark's.
        let gone = if b == a + LEN { 0 } else { LEN };
        found.remove(k);
        found.remove(left);
        for (at, _) in &mut found {
            *at -= if *at > b { gone + LEN } else { 0 } + if *at > a && *at < b { gone } else { 0 };
        }
    }
}

/// Puts `w` around what is between the marks at `a` and `b` of `p` and takes the marks away;
/// `false`, and nothing done, where a control crosses it.
fn field_of(p: &mut Paragraph, a: usize, b: usize, w: Wrapper) -> bool {
    let around = p.props_of_char(a).sdt.clone();
    // Every run from mark to mark has the marks' controls outermost, and no other control there goes on
    // outside.
    let inner = |from: usize, to: usize| -> HashSet<u32> {
        p.run_ranges().filter(|(r, _)| r.start < to && r.end > from).flat_map(|(_, c)| c.sdt.iter().skip(around.len()).map(|w| w.id)).collect()
    };
    let within = p
        .run_ranges()
        .filter(|(r, _)| r.start < b + LEN && r.end > a)
        .all(|(_, c)| c.sdt.len() >= around.len() && c.sdt.iter().zip(&around).all(|(x, y)| x.id == y.id));
    let inside = inner(a + LEN, b);
    if !within || p.props_of_char(b).sdt.len() != around.len() || !inside.is_disjoint(&inner(0, a)) || !inside.is_disjoint(&inner(b, p.len())) {
        return false;
    }
    let mark = p.mark.clone();
    let depth = around.len();
    // The end goes first, so the start stays where it is.
    let done = if b == a + LEN {
        let props = CharProps { sdt: around.into_iter().chain([w]).collect(), ..place_props(p, a) };
        p.delete(a, b + LEN).and_then(|()| p.insert_object(a, empty_place(), &props))
    } else {
        p.delete(b, b + LEN)
            .and_then(|()| p.delete(a, a + LEN))
            .and_then(|()| p.format(a, b - LEN, &|c: &mut CharProps| c.sdt.insert(depth.min(c.sdt.len()), w.clone())))
    };
    p.mark = mark;
    done.is_ok()
}

/// The formatting text put at the mark at `at` takes: that of the text before it, of the text after
/// it, or of the paragraph's mark.
fn place_props(p: &Paragraph, at: usize) -> CharProps {
    let text = |off: usize| p.object_at(off).is_none();
    let before = p.text.get(..at).and_then(|t| t.char_indices().next_back()).map(|(i, _)| i).filter(|i| text(*i));
    let after = Some(at + LEN).filter(|i| *i < p.len() && text(*i));
    let from = before.or(after).map_or(&p.mark, |i| p.props_of_char(i));
    CharProps { link: None, ins: None, del: None, control: None, fmt_change: None, sdt: Vec::new(), ..from.clone() }
}

fn wrap(b: &Block) -> &Vec<Wrapper> {
    match b {
        Block::Para(p) => &p.wrap,
        Block::Table(t) => &t.wrap,
    }
}

/// Makes a field of each pair of marks left in different paragraphs of `blocks`: the first where its
/// paragraph's text starts, the second where its paragraph's ends (or where the paragraph after the
/// field starts), when no control crosses it.
pub fn around_blocks(blocks: &mut Blocks, next: &mut u32) {
    let mut found: Vec<(usize, usize, El)> = blocks
        .iter()
        .enumerate()
        .filter_map(|(i, b)| Some((i, b.as_para()?)))
        .flat_map(|(i, p)| marks(p).into_iter().map(move |(at, e)| (i, at, e)))
        .collect();
    if found.len() > MAX_MARKS {
        return;
    }
    let mut left = 0;
    while let Some((from, a, start)) = found.get(left).cloned() {
        let end = found.iter().enumerate().skip(left + 1).find(|(_, (_, _, e))| ends(&start, e)).map(|(k, (i, b, _))| (k, *i, *b));
        let Some((k, to, b)) = end.filter(|(_, to, _)| start.name == START && *to > from) else {
            left += 1;
            continue;
        };
        // Only other marks may be between a mark and its paragraph's start or end.
        let only_marks = |i: usize, x: usize, y: usize| (x..y).step_by(LEN).all(|off| found.iter().any(|(j, at, _)| *j == i && *at == off));
        let len = blocks.get(to).and_then(|b| b.as_para()).map_or(0, Paragraph::len);
        let last = match () {
            () if !only_marks(from, 0, a) => None,
            () if only_marks(to, b + LEN, len) => Some(to),
            () if only_marks(to, 0, b) => Some(to - 1),
            () => None,
        };
        let depth = last.and_then(|last| depth_for(blocks, from, last));
        let (Some(last), Some(depth)) = (last, depth) else {
            left += 1;
            continue;
        };
        *next = next.saturating_add(1);
        let w = wrapper(&start, *next);
        for block in blocks.iter_mut().take(last + 1).skip(from) {
            match Arc::make_mut(block) {
                Block::Para(p) => p.wrap.insert(depth.min(p.wrap.len()), w.clone()),
                Block::Table(t) => t.wrap.insert(depth.min(t.wrap.len()), w.clone()),
            }
        }
        for (i, at) in [(to, b), (from, a)] {
            if let Some(Block::Para(p)) = blocks.get_mut(i).map(Arc::make_mut) {
                let mark = p.mark.clone();
                // Cannot fail: the mark is there.
                let _ = p.delete(at, at + LEN);
                p.mark = mark;
            }
        }
        found.remove(k);
        found.remove(left);
        for (i, at, _) in &mut found {
            if (*i == to && *at > b) || (*i == from && *at > a) {
                *at -= LEN;
            }
        }
    }
}

/// How many controls are around a field over the blocks `from..=last`: those that go past it, the
/// others there being inside it. `None` where one crosses it.
fn depth_for(blocks: &Blocks, from: usize, last: usize) -> Option<usize> {
    let of = |i: usize| -> Vec<u32> { blocks.get(i).map(|b| wrap(b).iter().map(|w| w.id).collect()).unwrap_or_default() };
    let shared: Vec<u32> = of(from).into_iter().zip(of(last)).take_while(|(x, y)| x == y).map(|(x, _)| x).collect();
    let others = |i: usize| -> HashSet<u32> { of(i).into_iter().filter(|id| !shared.contains(id)).collect() };
    let inside: HashSet<u32> = (from..=last).flat_map(&others).collect();
    let crossed = from.checked_sub(1).is_some_and(|i| !inside.is_disjoint(&others(i))) || !inside.is_disjoint(&others(last + 1));
    (!crossed && (from..=last).all(|i| of(i).starts_with(&shared))).then_some(shared.len())
}

/// The marks being written: a number of its own for each field, in the order they are written, as
/// the file has them; the numbers of the marks left in the text are not given again.
#[derive(Default)]
pub struct Marks {
    any: bool,
    taken: HashSet<String>,
    next: u32,
}

impl Marks {
    pub fn of(doc: &Document) -> Marks {
        fn walk(blocks: &Blocks, out: &mut Marks, depth: usize) {
            for b in blocks {
                out.any |= wrap(b).iter().any(is);
                match &**b {
                    Block::Para(p) => {
                        out.any |= p.runs.iter().any(|r| r.props.sdt.iter().any(is));
                        for (_, e) in marks(p) {
                            out.any = true;
                            out.taken.extend(e.attr("id").map(str::to_owned));
                        }
                    }
                    Block::Table(t) if depth < kition_doc_doc::MAX_TABLE_DEPTH => {
                        for cell in t.rows.iter().flat_map(|r| &r.cells) {
                            walk(&cell.blocks, out, depth + 1);
                        }
                    }
                    Block::Table(_) => {}
                }
            }
        }
        let mut out = Marks::default();
        walk(&doc.body, &mut out, 0);
        for part in doc.parts.values() {
            walk(&part.blocks, &mut out, 0);
        }
        out
    }

    /// The marks' namespace declaration, for the roots of the parts of a document that has any.
    pub fn declaration(&self) -> Option<(String, String)> {
        self.any.then(|| (format!("xmlns:{PREFIX}"), NAMESPACE.to_owned()))
    }

    /// The start and end marks of field `w`, with its name and whether it is read-only as the model
    /// has them. `None` when its `xml` does not read.
    pub fn markup(&mut self, w: &Wrapper) -> Option<(String, String)> {
        let mut e = crate::xml::parse(w.xml.as_bytes()).ok().filter(|e| e.name == START)?;
        while self.taken.contains(&self.next.to_string()) {
            self.next = self.next.saturating_add(1);
        }
        let id = self.next.to_string();
        self.next = self.next.saturating_add(1);
        let mut set = |name: &str, value: &str| match e.attrs.iter_mut().find(|(k, _)| k == name) {
            Some((_, v)) => value.clone_into(v),
            None => e.attrs.push((name.to_owned(), value.to_owned())),
        };
        set("id", &id);
        if let Some(c) = &w.content_control {
            set(NAME, c.name.as_deref().unwrap_or_default());
            set(READ_ONLY, if c.read_only { "1" } else { "0" });
        }
        Some((in_choice(&e.to_xml()), in_choice(&format!("<{END} id=\"{}\"/>", esc(&id)))))
    }
}
