//! The lists made from fields in the main text (a bibliography, an index, a table of figures, a table of
//! authorities): which of them Kition wrote, and writing those anew.
//!
//! Kition writes such a list as its field, which shows nothing itself, and the entries after it, paragraphs
//! in a style of their own. Any other list is another program's. It is never changed, wherever its field
//! begins or ends: it may have what Kition does not write, and nothing tells its entries from a person's
//! words beside them.

use kition_doc_doc::para::{InlineObject, OBJ};
use kition_doc_doc::props::{CharProps, TabAlign, TabLeader, TabStop};
use kition_doc_doc::{Document, ListField, Paragraph, Path, Pos, StoryRef, Style, StyleKind, para_block};

use super::{Left, Numbers, entries_for};
use crate::{CmdError, Session};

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
    let mut left = Left::new();
    for list in lists(doc) {
        if !list.own && wanted(list.kind) && !left.contains(&word(list.kind)) {
            left.push(word(list.kind));
        }
    }
    left
}

/// The paragraphs of the entries in the lists other programs wrote, as far as their styles tell, and from
/// where in each: in the first, from the field on.
pub fn entries_of_others(doc: &Document) -> Vec<(Path, usize)> {
    let styled = |i: usize| {
        let id = doc.body.get(i).and_then(|b| b.as_para()).and_then(|p| p.props.style.as_deref());
        id.and_then(|id| doc.styles.get(id)).is_some_and(|style| entry_style(&style.name))
    };
    let mut found = Vec::new();
    for list in lists(doc).into_iter().filter(|list| !list.own) {
        let after = list.at.path.last() + 1..doc.body.len();
        if list.at.path.depth() == 0 {
            found.extend(after.take_while(|i| styled(*i)).map(|i| (Path::top(i), 0)));
        }
        found.push((list.at.path, list.at.off));
    }
    found
}

/// Whether office programs give the style `name` to the entries of a list they make.
fn entry_style(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let numbered = |stem: &str| name.strip_prefix(stem).is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']));
    matches!(name.as_str(), "bibliography" | "index heading" | "table of figures" | "table of authorities" | "toa heading") || numbered("index ")
}

/// Writes the entries of the list whose field was just put in at `at`.
pub(super) fn fill(s: &mut Session, at: &Pos) -> Result<(), CmdError> {
    let found = lists(&s.doc).into_iter().find(|list| list.own && list.at == *at);
    found.map_or(Ok(()), |list| write(s, &list, Numbers::Listed))
}

/// Writes the lists of the `wanted` kinds that Kition wrote anew, each where it is.
pub(super) fn rebuild(s: &mut Session, wanted: impl Fn(ListField) -> bool, numbers: Numbers) -> Result<(), CmdError> {
    let mut n = 0;
    // Looked for again after each: the entries before it may be more now, or fewer.
    while let Some(list) = lists(&s.doc).into_iter().nth(n) {
        n += 1;
        if list.own && wanted(list.kind) {
            write(s, &list, numbers)?;
        }
    }
    Ok(())
}

/// Writes the entries of Kition's own `list` after its field, in the place of those there.
fn write(s: &mut Session, list: &List, numbers: Numbers) -> Result<(), CmdError> {
    let lines = entries_for(s, list.kind, &list.code, numbers);
    if s.doc.styles.get(ENTRY_STYLE).is_none() {
        s.doc.styles.upsert(Style {
            id: ENTRY_STYLE.into(),
            name: "List Entry".into(),
            kind: StyleKind::Paragraph,
            based_on: Some("Normal".into()),
            para: kition_doc_doc::ParaProps { space_after: Some(4.0), ..Default::default() },
            hidden: true,
            ..Default::default()
        });
    }
    let width = crate::cmd::page::sect(s).text_width();
    let entries = lines.into_iter().map(|(text, hanging)| {
        let mut para = Paragraph::with_text(&text, CharProps::default()).styled(ENTRY_STYLE);
        if hanging {
            para.props.indent_left = Some(36.0);
            para.props.indent_first = Some(-36.0);
        }
        if text.contains('\t') {
            para.props.tabs = Some(vec![TabStop { pos: width - 0.5, align: TabAlign::Right, leader: TabLeader::Dot }]);
        }
        para_block(para)
    });
    let first = list.at.path.last() + 1;
    let there = s.doc.body.iter().skip(first).take_while(|b| b.as_para().is_some_and(is_entry)).count();
    s.doc.body.splice(first..first + there, entries);
    Ok(())
}
