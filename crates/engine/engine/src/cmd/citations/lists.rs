//! The lists made from fields in the main text (a bibliography, an index, a table of figures, a table of
//! authorities): which of them Kition wrote, and writing those anew.
//!
//! Kition writes such a list as its field, which shows nothing itself, and the entries after it, paragraphs
//! in a style of their own. Any other list is another program's. It is never changed, wherever its field
//! begins or ends: it may have what Kition does not write, and nothing tells its entries from a person's
//! words beside them. Only the page numbers in it that are fields follow, as all such fields do.
//!
//! Writing a list anew takes what a person changed in its entries. So a run that was not asked for it
//! ([`follow`]) writes only the one that still is as Kition wrote it.

use std::ops::Range;

use kition_doc_doc::para::{InlineObject, OBJ};
use kition_doc_doc::props::{CharProps, TabAlign, TabLeader, TabStop};
use kition_doc_doc::{Document, ListField, ParaProps, Paragraph, Path, Pos, StoryRef, Style, StyleKind, para_block};

use super::{ENTRIES, Left, Numbers, entries_for};
use crate::Session;

/// The style of the entries Kition writes.
const ENTRY_STYLE: &str = "ListEntry";

/// The word for a list in an answer ([`super::told`]).
fn word(list: ListField) -> &'static str {
    match list {
        ListField::Bibliography => "bibliography",
        ListField::Index => "index",
        ListField::Figures => "tableOfFigures",
        ListField::Authorities => "tableOfAuthorities",
    }
}

/// A list in the main text, by the field that makes it.
struct List {
    kind: ListField,
    code: String,
    /// Where its field is.
    at: Pos,
    /// Whether Kition wrote it.
    own: bool,
}

/// The lists of the main text that are not locked.
fn lists(doc: &Document) -> Vec<List> {
    doc.para_paths(StoryRef::Body).into_iter().flat_map(|path| lists_in(doc, &path)).collect()
}

/// The lists of the paragraph at `path`; one of them at most is Kition's own, as the entries after the
/// paragraph are of one. That is the one whose field is marked as Kition's ([`mark`]); in a file saved
/// before fields were marked, the one that ends its paragraph and has entries in Kition's style right
/// after it. In doubt a list is another program's.
fn lists_in(doc: &Document, path: &Path) -> Vec<List> {
    let Some(p) = doc.para(StoryRef::Body, path) else { return Vec::new() };
    let mut found = Vec::new();
    let mut marked = None;
    for (off, object) in p.object_offsets().into_iter().zip(&p.objects) {
        let (code, empty) = match object {
            InlineObject::Field { instr, result, locked: false, .. } => (instr, result.is_empty()),
            InlineObject::FieldStart { instr, locked: false } => (instr, false),
            _ => continue,
        };
        let Some(kind) = ListField::of(code) else { continue };
        if empty && marked.is_none() && p.props_of_char(off).style.as_deref() == Some(ListField::OWN) {
            marked = Some(found.len());
        }
        found.push(List { kind, code: code.trim().to_owned(), at: Pos::new(StoryRef::Body, path.clone(), off), own: false });
    }
    if path.depth() == 0 {
        let last = matches!(p.objects.last(), Some(InlineObject::Field { result, .. }) if result.is_empty() && p.text.ends_with(OBJ));
        let entries = || {
            let next = doc.body.get(path.last() + 1).and_then(|b| b.as_para());
            next.is_some_and(is_entry) && doc.styles.get(ENTRY_STYLE).is_some_and(|style| style.hidden)
        };
        let own = marked.or_else(|| (found.len() == 1 && last && entries()).then_some(0));
        if let Some(list) = own.and_then(|n| found.get_mut(n)) {
            list.own = true;
        }
    }
    found
}

fn is_entry(p: &Paragraph) -> bool {
    p.props.style.as_deref() == Some(ENTRY_STYLE)
}

/// Marks the field of a list put in the document, whose formatting is `props`, as Kition's own.
pub(super) fn mark(doc: &mut Document, props: &mut CharProps) {
    if doc.styles.get(ListField::OWN).is_none() {
        doc.styles.upsert(Style {
            id: ListField::OWN.into(),
            name: "List Field".into(),
            kind: StyleKind::Character,
            hidden: true,
            ..Default::default()
        });
    }
    props.style = Some(ListField::OWN.into());
}

/// Whether the main text has an unlocked list of this `kind` that Kition wrote.
pub(super) fn any(doc: &Document, kind: ListField) -> bool {
    lists(doc).iter().any(|list| list.own && list.kind == kind)
}

/// The lists of the `wanted` kinds that another program wrote, which stay as they are.
pub(super) fn others(doc: &Document, wanted: impl Fn(ListField) -> bool) -> Left {
    named(doc, |list| wanted(list.kind).then(|| word(list.kind)))
}

/// Those that are no bibliography, after an update of the fields: it writes the page numbers that are fields.
pub(super) fn others_updated(doc: &Document) -> Left {
    named(doc, |list| match list.kind {
        ListField::Bibliography => None,
        ListField::Figures if has_page_fields(doc, &list.at) => Some(ENTRIES),
        kind => Some(word(kind)),
    })
}

/// The words `name` gives the lists another program wrote, each once.
fn named(doc: &Document, name: impl Fn(&List) -> Option<&'static str>) -> Left {
    let mut left = Left::new();
    for word in lists(doc).iter().filter(|list| !list.own).filter_map(name) {
        if !left.contains(&word) {
            left.push(word);
        }
    }
    left
}

/// Whether the first entry of the list whose field is `at` shows its page by a field that an update writes. The
/// entry is in the paragraph of the list's field, or in the next one if nothing comes after that field.
fn has_page_fields(doc: &Document, at: &Pos) -> bool {
    let Some(p) = doc.para(at.story, &at.path) else { return false };
    let places = doc.bookmarks();
    let page = |object: &InlineObject| {
        let InlineObject::Field { instr, locked: false, .. } = object else { return false };
        let mut words = instr.split_whitespace();
        words.next() == Some("PAGEREF") && words.next().is_some_and(|place| places.iter().any(|(name, _)| name == place))
    };
    if at.off + OBJ.len_utf8() < p.len() {
        return p.object_offsets().into_iter().zip(&p.objects).any(|(off, object)| off > at.off && page(object));
    }
    let next = (at.path.depth() == 0).then(|| doc.body.get(at.path.last() + 1)?.as_para()).flatten();
    next.is_some_and(|p| p.objects.iter().any(page))
}

/// Writes the entries of the list whose field was just put in at `at`. The citations stay as they are, so a
/// bibliography takes its numbers from them.
pub(super) fn fill(s: &mut Session, at: &Pos) {
    if let Some(list) = lists(&s.doc).into_iter().find(|list| list.own && list.at == *at) {
        write(s, &list, Numbers::Shown);
    }
}

/// Writes the lists of the `wanted` kinds that Kition wrote anew, each where it is.
pub(super) fn rebuild(s: &mut Session, wanted: impl Fn(ListField) -> bool, numbers: Numbers) {
    let mut n = 0;
    // Looked for again after each: the entries before it may be more now, or fewer.
    while let Some(list) = lists(&s.doc).into_iter().nth(n) {
        n += 1;
        if list.own && wanted(list.kind) {
            write(s, &list, numbers);
        }
    }
}

/// Kition's own bibliographies follow a changed source: one whose entries are still those the sources gave before
/// (`was`) is written anew. Answers whether one stays, with something else in it: what a person changed by hand.
pub(super) fn follow(s: &mut Session, was: &[Paragraph], numbers: Numbers) -> bool {
    let now = bibliography(s, numbers);
    if now == was {
        return false;
    }
    let mut stays = false;
    // From the last one: writing it moves none of those before it.
    for list in lists(&s.doc).iter().rev().filter(|list| list.own && list.kind == ListField::Bibliography) {
        let there = there(&s.doc, list);
        let shown = s.doc.body.get(there.clone()).into_iter().flatten().filter_map(|b| b.as_para()).map(without_id);
        if shown.eq(was.iter().cloned()) {
            put(s, there, now.clone());
        } else {
            stays = true;
        }
    }
    stays
}

/// `p` without the id a file gives a paragraph, which is nothing a person changes.
fn without_id(p: &Paragraph) -> Paragraph {
    Paragraph { props: ParaProps { para_id: None, ..p.props.clone() }, ..p.clone() }
}

/// The entries of a bibliography as the sources and their style give them now.
pub(super) fn bibliography(s: &mut Session, numbers: Numbers) -> Vec<Paragraph> {
    entries(s, ListField::Bibliography, "", numbers)
}

/// The entries of a list of this `kind` with the field code `code`, as Kition writes them.
fn entries(s: &mut Session, kind: ListField, code: &str, numbers: Numbers) -> Vec<Paragraph> {
    let lines = entries_for(s, kind, code, numbers);
    let width = crate::cmd::page::sect(s).text_width();
    let entry = |(text, hanging): (String, bool)| {
        let mut para = Paragraph::with_text(&text, CharProps::default()).styled(ENTRY_STYLE);
        if hanging {
            para.props.indent_left = Some(36.0);
            para.props.indent_first = Some(-36.0);
        }
        if text.contains('\t') {
            para.props.tabs = Some(vec![TabStop { pos: width - 0.5, align: TabAlign::Right, leader: TabLeader::Dot }]);
        }
        para
    };
    lines.into_iter().map(entry).collect()
}

/// Where in the text the entries of Kition's own `list` are: the paragraphs in their style after its field.
fn there(doc: &Document, list: &List) -> Range<usize> {
    let first = list.at.path.last() + 1;
    first..first + doc.body.iter().skip(first).take_while(|b| b.as_para().is_some_and(is_entry)).count()
}

/// Writes the entries of Kition's own `list` after its field, in the place of those there.
fn write(s: &mut Session, list: &List, numbers: Numbers) {
    let entries = entries(s, list.kind, &list.code, numbers);
    put(s, there(&s.doc, list), entries);
}

/// Puts `entries` in the place of those `there`.
fn put(s: &mut Session, there: Range<usize>, entries: Vec<Paragraph>) {
    if s.doc.styles.get(ENTRY_STYLE).is_none() {
        s.doc.styles.upsert(Style {
            id: ENTRY_STYLE.into(),
            name: "List Entry".into(),
            kind: StyleKind::Paragraph,
            based_on: Some("Normal".into()),
            para: ParaProps { space_after: Some(4.0), ..Default::default() },
            hidden: true,
            ..Default::default()
        });
    }
    s.doc.body.splice(there, entries.into_iter().map(para_block));
}
