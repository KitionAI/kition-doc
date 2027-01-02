//! The lists made from fields in the main text (a bibliography, an index, a table of figures, a table of
//! authorities): where the entries of each one are, and writing them anew.
//!
//! Kition writes such a list as a paragraph with its field and the entries after it, in a style of their
//! own. Another program's list is its field, from one end to the other; its entries keep the look they
//! have there. Where nobody can tell which paragraphs are the list, and where another program made it from
//! more than Kition writes, it stays as it is: written anew, it would be there twice or lose something.

use kition_doc_doc::para::{InlineObject, OBJ};
use kition_doc_doc::props::{CharProps, TabAlign, TabLeader, TabStop};
use kition_doc_doc::{Document, ListField, Paragraph, Path, Pos, StoryRef, para_block};

use super::{Line, Numbers, citing, entries_for, shows};
use crate::{CmdError, Session};

/// The style of the entries Kition writes.
const ENTRY_STYLE: &str = "ListEntry";

/// The word for a list in an answer ([`super::told`]).
pub(super) fn word(list: ListField) -> &'static str {
    match list {
        ListField::Bibliography => "bibliography",
        ListField::Index => "index",
        ListField::Figures => "tableOfFigures",
        ListField::Authorities => "tableOfAuthorities",
    }
}

/// Where the entries of a list are.
enum Entries {
    /// In the paragraphs of [`ENTRY_STYLE`] after the field's: Kition's own.
    After,
    /// In the field, all of them in its result.
    Within,
    /// Between the two ends of the field.
    Between(Pos),
    /// Nobody can tell.
    Unknown,
}

/// A list in the main text, by the field that makes it.
struct List {
    kind: ListField,
    code: String,
    /// Where its field is, or begins.
    at: Pos,
    entries: Entries,
}

/// The lists of the main text that are not locked, the first of a paragraph.
fn lists(doc: &Document) -> Vec<List> {
    let found = |path: Path| {
        let p = doc.para(StoryRef::Body, &path)?;
        let (off, kind, code, result) = p.object_offsets().into_iter().zip(&p.objects).find_map(|(off, object)| match object {
            InlineObject::Field { instr, result, locked: false, .. } => Some((off, ListField::of(instr)?, instr, Some(result))),
            InlineObject::FieldStart { instr, locked: false } => Some((off, ListField::of(instr)?, instr, None)),
            _ => None,
        })?;
        let at = Pos::new(StoryRef::Body, path, off);
        let entries = match result {
            _ if at.path.depth() > 0 => Entries::Unknown,
            None => doc
                .field_ranges(StoryRef::Body)
                .into_iter()
                .find(|range| range.start == at)
                .map_or(Entries::Unknown, |range| Entries::Between(range.end)),
            Some(result) if !result.is_empty() => Entries::Within,
            Some(_) if loose(doc, p, &at) => Entries::Unknown,
            Some(_) => Entries::After,
        };
        Some(List { kind, code: code.trim().to_owned(), at, entries })
    };
    doc.para_paths(StoryRef::Body).into_iter().filter_map(found).collect()
}

/// Whether a list whose field at `at` in `p` is empty has entries of another program after it, in the
/// field's own paragraph or the next one: the field's end was lost, and with it where they end.
fn loose(doc: &Document, p: &Paragraph, at: &Pos) -> bool {
    let theirs = |p: &Paragraph| p.props.style.as_deref().is_some_and(|id| doc.styles.get(id).is_some_and(|style| entry_style(&style.name)));
    let next = doc.body.get(at.path.last() + 1).and_then(|b| b.as_para());
    (theirs(p) && shows(p, at.off + OBJ.len_utf8()..p.len())) || next.is_some_and(theirs)
}

/// Whether office programs give the style `name` to the entries of a list they make.
fn entry_style(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let numbered = |stem: &str| name.strip_prefix(stem).is_some_and(|n| n.len() == 1 && n.starts_with(|c: char| ('1'..='9').contains(&c)));
    matches!(name.as_str(), "bibliography" | "index heading" | "table of figures" | "table of authorities") || numbered("index ")
}

/// Whether the main text has an unlocked list of this `kind`.
pub(super) fn any(doc: &Document, kind: ListField) -> bool {
    lists(doc).iter().any(|list| list.kind == kind)
}

/// Writes the entries of the list just put in the document, whose field is at `at`.
pub(super) fn fill(s: &mut Session, at: &Pos) -> Result<(), CmdError> {
    let found = lists(&s.doc).into_iter().find(|list| list.at == *at);
    let Some(list) = found else { return Ok(()) };
    write_after(s, &list, Numbers::Listed)
}

/// Writes the lists `wanted` anew, each where it is, and answers those that stay as they are.
pub(super) fn rebuild(s: &mut Session, wanted: impl Fn(ListField) -> bool, numbers: Numbers) -> Result<Vec<&'static str>, CmdError> {
    let mut left = Vec::new();
    let mut n = 0;
    // Looked for again after each: the entries before it may be more now, or fewer.
    while let Some(list) = lists(&s.doc).into_iter().nth(n) {
        n += 1;
        if !wanted(list.kind) {
            continue;
        }
        let written = match &list.entries {
            Entries::After => {
                write_after(s, &list, numbers)?;
                true
            }
            Entries::Unknown => false,
            Entries::Within | Entries::Between(_) => match lines(s, &list, numbers) {
                Some(lines) => write_inside(s, &list, &lines)?,
                None => false,
            },
        };
        if !written && !left.contains(&word(list.kind)) {
            left.push(word(list.kind));
        }
    }
    Ok(left)
}

/// Kition's own list: its entries are the paragraphs of their style after the field's.
fn write_after(s: &mut Session, list: &List, numbers: Numbers) -> Result<(), CmdError> {
    let first = list.at.path.last() + 1;
    let lines = entries_for(s, list.kind, &list.code, false, numbers);
    if s.doc.styles.get(ENTRY_STYLE).is_none() {
        s.doc.styles.upsert(kition_doc_doc::Style {
            id: ENTRY_STYLE.into(),
            name: "List Entry".into(),
            kind: kition_doc_doc::StyleKind::Paragraph,
            based_on: Some("Normal".into()),
            para: kition_doc_doc::ParaProps { space_after: Some(4.0), ..Default::default() },
            hidden: true,
            ..Default::default()
        });
    }
    let width = crate::cmd::page::sect(s).text_width();
    let written: Vec<Paragraph> = lines
        .into_iter()
        .map(|line| {
            let mut para = Paragraph::with_text(&line.text, CharProps::default()).styled(ENTRY_STYLE);
            if line.hanging {
                para.props.indent_left = Some(36.0);
                para.props.indent_first = Some(-36.0);
            }
            if line.text.contains('\t') {
                para.props.tabs = Some(vec![TabStop { pos: width - 0.5, align: TabAlign::Right, leader: TabLeader::Dot }]);
            }
            para
        })
        .collect();
    let after = s.doc.body.iter().skip(first).map_while(|b| b.as_para());
    let there: Vec<&Paragraph> = after.take_while(|p| p.props.style.as_deref() == Some(ENTRY_STYLE)).collect();
    // As it is already: the very paragraphs stay.
    let same = |(was, is): (&&Paragraph, &Paragraph)| {
        was.props.para_id.is_some_and(|id| {
            let mut is = is.clone();
            is.props.para_id = Some(id);
            **was == is
        }) || **was == *is
    };
    if there.len() == written.len() && there.iter().zip(&written).all(same) {
        return Ok(());
    }
    let there = there.len();
    s.doc.body.splice(first..first + there, written.into_iter().map(para_block));
    Ok(())
}

/// The words of a field's code; one in quotes may have spaces.
fn words(code: &str) -> Vec<String> {
    let (mut out, mut word, mut quoted) = (Vec::new(), None::<String>, false);
    for c in code.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => out.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out
}

/// Whether every switch in `words` is one of `known`.
fn only(words: &[String], known: &[&str]) -> bool {
    words.iter().filter(|word| word.starts_with('\\')).all(|word| known.iter().any(|known| word.eq_ignore_ascii_case(known)))
}

/// The entries of a list another program made; `None` for one it made from more than Kition writes (an
/// entry below another, a page range, a table of authorities' categories), and for one with entries whose
/// source or caption Kition does not find.
fn lines(s: &mut Session, list: &List, numbers: Numbers) -> Option<Vec<Line>> {
    let code = words(&list.code);
    let value = |switch: &str| code.iter().skip_while(|word| !word.eq_ignore_ascii_case(switch)).nth(1);
    let codes = |name: &str| -> Vec<(StoryRef, Vec<String>)> {
        let mut out = Vec::new();
        for (story, path) in citing(&s.doc) {
            for object in s.doc.para(story, &path).into_iter().flat_map(|p| &p.objects) {
                let InlineObject::Field { instr, .. } = object else { continue };
                let code = words(instr);
                if code.first().is_some_and(|word| word.eq_ignore_ascii_case(name)) {
                    out.push((story, code));
                }
            }
        }
        out
    };
    let mut letters = true;
    let mut captions = None;
    let written = match list.kind {
        ListField::Bibliography => {
            let listed = |tag: &String| s.doc.sources.iter().any(|source| source.tag == *tag);
            only(&code, &["\\l"]) && codes("CITATION").iter().all(|(_, code)| code.get(1).is_some_and(listed))
        }
        ListField::Index => {
            let letter = value("\\h");
            letters = letter.is_some();
            let plain = |entry: &[String]| entry.get(1).is_some_and(|text| !text.contains(':')) && only(entry, &["\\b", "\\i"]);
            only(&code, &["\\c", "\\h", "\\z"])
                && letter.is_none_or(|letter| letter == "A")
                && codes("XE").iter().all(|(story, entry)| *story == StoryRef::Body && plain(entry))
        }
        ListField::Figures => {
            let label = value("\\c");
            captions = Some(codes("SEQ").iter().filter(|(_, code)| code.get(1) == label).count());
            only(&code, &["\\c", "\\h", "\\z"])
        }
        ListField::Authorities => false,
    };
    let mut lines = if written { entries_for(s, list.kind, &list.code, true, numbers) } else { Vec::new() };
    lines.retain(|line| letters || !line.letter);
    (!lines.is_empty() && captions.is_none_or(|captions| captions == lines.len())).then_some(lines)
}

/// Writes `lines` in the place of the entries in the field of `list`, in the look those have, and answers
/// whether it did: where a section ends among them, they stay.
fn write_inside(s: &mut Session, list: &List, lines: &[Line]) -> Result<bool, CmdError> {
    const MARK: usize = OBJ.len_utf8();
    let at = &list.at;
    let Some(first) = s.doc.para_at(at).cloned() else { return Ok(false) };
    let end = match &list.entries {
        Entries::Between(end) => end.clone(),
        // The result of a field in one paragraph: the field around it, as with one that goes over several.
        _ => {
            let Some(InlineObject::Field { result, code_fields, .. }) = first.object_at(at.off) else { return Ok(false) };
            if matches!(lines, [line] if line.text == *result) {
                return Ok(true);
            }
            if !code_fields.is_empty() {
                return Ok(false);
            }
            let (result, props) = (result.clone(), first.props_of_char(at.off).clone());
            let p = s.doc.para_mut(at.story, &at.path)?;
            p.delete(at.off, at.off + MARK)?;
            p.insert_object(at.off, InlineObject::FieldStart { instr: list.code.clone(), locked: false }, &props)?;
            let shown = p.insert_text(at.off + MARK, &result, &props)?;
            p.insert_object(at.off + MARK + shown, InlineObject::FieldEnd, &props)?;
            Pos { off: at.off + MARK + shown, ..at.clone() }
        }
    };
    let (Some(first), Some(last)) = (s.doc.para_at(at).cloned(), s.doc.para_at(&end).cloned()) else { return Ok(false) };
    let (from, to) = (at.path.last(), end.path.last());
    let begins = at.off + MARK;
    // The ends of the field may stand in paragraphs of their own, beside the entries: those stay as they are.
    let closes = to > from && !shows(&last, 0..end.off);
    let bottom = if closes { to - 1 } else { to };
    let opens = from < bottom && !shows(&first, begins..first.len());
    let top = if opens { from + 1 } else { from };
    // The entries there, without what is before and after the field in its paragraphs.
    let mut there = Vec::new();
    for n in top..=bottom {
        let mut entry = s.doc.body.get(n).and_then(|b| b.as_para()).cloned();
        if let Some(p) = entry.as_mut() {
            if n == to && !closes {
                p.delete(end.off, p.len())?;
            }
            if n == from && !opens {
                p.delete(0, begins)?;
            }
        }
        there.push(entry);
    }
    if there.len() == lines.len() && there.iter().zip(lines).all(|(p, line)| p.as_ref().is_some_and(|p| p.plain_text() == line.text)) {
        return Ok(true);
    }
    if there.iter().rev().skip(1).flatten().any(|p| p.section.is_some()) {
        return Ok(false);
    }
    // An entry looks as one there does: a letter of an index as its headings, if there are any. The
    // paragraph the field begins in may be the list's heading.
    let named = |name: &str| {
        let is = |id: &str| s.doc.styles.get(id).is_some_and(|style| style.name.eq_ignore_ascii_case(name));
        there.iter().flatten().find(|p| p.props.style.as_deref().is_some_and(is))
    };
    let headed = !opens && shows(&first, 0..at.off);
    let any = there.iter().skip(usize::from(headed)).flatten().next().unwrap_or(&first);
    let (entry, letter) = (named("index 1").unwrap_or(any), named("index heading").unwrap_or(any));
    let mut written = Vec::new();
    for line in lines {
        let look = if line.letter { letter } else { entry };
        let mut p = Paragraph { wrap: look.wrap.clone(), ..look.emptied() };
        p.insert_text(0, &line.text, &p.mark.clone())?;
        written.push(p);
    }
    // The ends of comments and bookmarks that reach out of the list stay, after its last entry.
    let start = if opens { Pos::body(top, 0) } else { Pos { off: begins, ..at.clone() } };
    let stop = if closes { Pos::body(to, 0) } else { end.clone() };
    let (starts, ends): (Vec<_>, Vec<_>) = s
        .doc
        .kept_markers_in(&start, &stop)
        .into_iter()
        .partition(|(o, _)| matches!(o, InlineObject::CommentStart { .. } | InlineObject::BookmarkStart { .. }));
    if let Some(p) = written.last_mut() {
        for (object, props) in starts.into_iter().chain(ends) {
            p.insert_object(p.len(), object, &props)?;
        }
        if !closes {
            let mut rest = last;
            rest.delete(0, end.off)?;
            p.append(rest);
        }
    }
    if !opens && let Some(p) = written.first_mut() {
        let mut head = first;
        head.delete(begins, head.len())?;
        head.append(std::mem::take(p));
        *p = head;
    }
    let section = s.doc.body.get(bottom).and_then(|b| b.as_para()).and_then(|p| p.section.clone());
    for p in &mut written {
        p.section = None;
    }
    if let Some(p) = written.last_mut() {
        p.section = section;
    }
    s.doc.body.splice(top..=bottom, written.into_iter().map(para_block));
    Ok(true)
}
