//! References tab: table of contents, footnotes/endnotes, captions; field updates.

use kition_doc_doc::para::{InlineObject, NoteKind, OBJ};
use kition_doc_doc::props::{CharProps, NumRef, TabAlign, TabLeader, TabStop};
use kition_doc_doc::{Block, ListField, Paragraph, PartKind, Path, Pos, StoryRef, para_block};
use serde_json::{Value, json};

use super::citations::{CONTENTS, Left, shows, told};
use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("toc.insert", "Table of Contents", "References › Table of Contents", insert_toc)
            .params(r#"{"levels"?: 1-9, "title"?: string}"#),
        CommandSpec::new("toc.update", "Update Table", "References › Table of Contents", |s, _| {
            let left = update_toc(s)?;
            Ok(told(sel_result(s)?, &left))
        }),
        CommandSpec::new("toc.remove", "Remove Table of Contents", "References › Table of Contents", |s, _| {
            if let Some((start, end)) = toc_range(s) {
                if toc_is_loose(s, (start, end)) {
                    return Ok(told(sel_result(s)?, &vec![CONTENTS]));
                }
                for i in (start..=end).rev() {
                    s.doc.remove_block(StoryRef::Body, &Path::top(i))?;
                }
                s.clamp_selection();
            }
            sel_result(s)
        }),
        CommandSpec::new("toc.addText", "Add Text", "References › Table of Contents", |s, v| {
            let level = p::u64(v, "level").unwrap_or(0).min(9) as u8;
            super::para::fmt(s, &|pp| pp.outline_level = if level == 0 { Some(9) } else { Some(level - 1) })
        })
        .params(r#"{"level": 0 (do not show) | 1-9}"#),
        CommandSpec::new("footnote.insert", "Insert Footnote", "References › Footnotes", |s, v| note(s, v, NoteKind::Footnote))
            .key("Mod+Alt+F")
            .params(r#"{"text"?: string} (with text the caret stays in the body after the reference; without, it goes into the note, and header.close brings it back)"#),
        CommandSpec::new("endnote.insert", "Insert Endnote", "References › Footnotes", |s, v| note(s, v, NoteKind::Endnote))
            .key("Mod+Alt+D")
            .params(r#"{"text"?: string} (with text the caret stays in the body after the reference; without, it goes into the note, and header.close brings it back)"#),
        CommandSpec::new("footnote.next", "Next Footnote", "References › Footnotes", |s, _| {
            let caret = s.sel.focus.clone();
            let refs = note_refs(s);
            if let Some(p) = refs.iter().find(|p| **p > caret).or(refs.first()) {
                s.sel = Selection::caret(p.clone());
            }
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("footnote.show", "Show Notes", "References › Footnotes", |s, _| {
            let mut out = Vec::new();
            for (id, part) in &s.doc.parts {
                if matches!(part.kind, PartKind::Footnote | PartKind::Endnote) {
                    out.push(json!({"id": id, "kind": part.kind, "text": s.doc.plain_text(StoryRef::Part(*id))}));
                }
            }
            Ok(Value::Array(out))
        })
        .pure(),
        CommandSpec::new("caption.insert", "Insert Caption", "References › Captions", caption)
            .params(r#"{"label"?: string (the caption's label, written before its number: Figure, Table, Equation…; default Figure), "text"?: string}"#),
        CommandSpec::new("field.updateAll", "Update Field", "References", |s, _| {
            let left = update_fields(s)?;
            Ok(told(sel_result(s)?, &left))
        })
        .key("F9"),
    ]
}

/// A heading the table of contents lists: its path, outline level, text and list number.
struct Heading {
    path: Path,
    level: u8,
    text: String,
    /// The number its list gives it ("1.2"), as the page shows it; bullets are left out.
    number: Option<String>,
}

/// Headings (outline level < levels) in the body, with their list numbers: every numbered
/// paragraph counts, in document order, as the page numbers them.
fn headings(s: &Session, levels: u8) -> Vec<Heading> {
    let mut v = Vec::new();
    let mut counters = kition_doc_doc::numbering::Counters::default();
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        let style = p.props.style.as_deref().unwrap_or("Normal");
        if s.doc.styles.is_toc_entry(style) {
            continue;
        }
        let rp = s.doc.styles.resolve_para(&p.props);
        let number = p
            .props
            .numbering
            .or(rp.numbering)
            .filter(|n| n.num != 0)
            .and_then(|n| counters.next_label(&s.doc.numbering, n.num, n.level))
            .filter(|(_, level)| level.format != kition_doc_doc::section::NumFormat::Bullet)
            .map(|(label, _)| label);
        if path.depth() > 0 || s.doc.styles.is_toc_heading(style) {
            continue;
        }
        if let Some(level) = rp.outline_level
            && level < levels
        {
            let text = p.plain_text().replace(['\u{000C}', '\n', '\t'], " ").trim().to_string();
            if !text.is_empty() {
                v.push(Heading { path, level, text, number: number.filter(|n| !n.trim().is_empty()) });
            }
        }
    }
    v
}

/// The body's headings in document order, for a navigation pane: each one's block, its level from 1,
/// its text and the number its list gives it (`headings`); and which of them the caret is under, the
/// last at or before it (none before the first heading or outside the body).
pub fn outline(s: &Session) -> Value {
    let headings = headings(s, 9);
    let focus = &s.sel.focus;
    let under = (focus.story == StoryRef::Body).then(|| headings.iter().rposition(|heading| heading.path <= focus.path)).flatten();
    json!({
        "headings": headings.iter().map(|heading| json!({
            "block": heading.path.last(),
            "level": heading.level + 1,
            "text": heading.text,
            "number": heading.number,
        })).collect::<Vec<_>>(),
        "current": under,
    })
}

/// Whether `o` is the field of a table of contents: a `TOC` that makes no table of figures.
fn is_toc(o: &InlineObject) -> bool {
    matches!(o, InlineObject::Field { instr, .. } if instr.trim_start().to_ascii_uppercase().starts_with("TOC") && ListField::of(instr).is_none())
}

/// The TOC block range in the body: the paragraph holding the TOC field and the TOC entries after it.
fn toc_range(s: &Session) -> Option<(usize, usize)> {
    let start = s.doc.body.iter().position(|b| b.as_para().is_some_and(|p| p.objects.iter().any(is_toc)))?;
    let mut end = start;
    while let Some(Block::Para(p)) = s.doc.body.get(end + 1).map(|b| &**b) {
        if p.props.style.as_deref().is_some_and(|st| s.doc.styles.is_toc_entry(st)) {
            end += 1;
        } else {
            break;
        }
    }
    Some((start, end))
}

/// Whether nobody can tell which paragraphs are the entries of the table of contents at `start..=end`:
/// the first is there, after the field in its paragraph, and has no style of such an entry.
fn toc_is_loose(s: &Session, (start, end): (usize, usize)) -> bool {
    let Some(p) = s.doc.body.get(start).and_then(|b| b.as_para()).filter(|_| start == end) else { return false };
    let known = p.props.style.as_deref().is_some_and(|id| s.doc.styles.is_toc_heading(id) || s.doc.styles.is_toc_entry(id));
    let field = p.object_offsets().into_iter().zip(&p.objects).find(|(_, o)| is_toc(o));
    !known && field.is_some_and(|(off, _)| shows(p, off + OBJ.len_utf8()..p.len()))
}

fn toc_levels(s: &Session, start: usize) -> u8 {
    s.doc
        .body
        .get(start)
        .and_then(|b| b.as_para())
        .and_then(|p| {
            p.objects.iter().find_map(|o| match o {
                InlineObject::Field { instr, .. } => instr
                    .split("\\o")
                    .nth(1)
                    .and_then(|r| r.trim().trim_matches('"').split('-').nth(1))
                    .and_then(|n| n.trim_matches('"').parse::<u8>().ok()),
                _ => None,
            })
        })
        .unwrap_or(3)
        .clamp(1, 9)
}

fn insert_toc(s: &mut Session, v: &Value) -> CmdResult {
    if toc_range(s).is_some() {
        let left = update_toc(s)?;
        return Ok(told(sel_result(s)?, &left));
    }
    let levels = p::u64(v, "levels").unwrap_or(3).clamp(1, 9) as u8;
    let title = p::str(v, "title").unwrap_or("Contents").to_string();
    let at = delete_selection(s)?;
    if at.story != StoryRef::Body || at.path.depth() > 0 {
        return Err(CmdError::Failed("a table of contents goes in the main text".into()));
    }
    // Title paragraph carrying the TOC field marker; never numbered like the Heading 1 its
    // style is based on.
    let mut head = Paragraph::with_text(&title, CharProps::default()).styled("TOCHeading");
    head.props.numbering = Some(NumRef { num: 0, level: 0 });
    head.insert_object(
        head.len(),
        InlineObject::Field {
            instr: format!("TOC \\o \"1-{levels}\" \\h \\z \\u"),
            result: String::new(),
            locked: false,
            code_runs: Vec::new(),
            code_fields: Vec::new(),
        },
        &CharProps::default(),
    )?;
    let i = if s.doc.para_at(&at).is_some_and(|p| p.is_empty()) { at.path.last() } else { s.doc.split_paragraph(&at)?.path.last() };
    s.doc.insert_block(StoryRef::Body, &Path::top(i), Block::Para(head))?;
    update_toc(s)?;
    sel_result(s)
}

/// Regenerate the TOC entries with page numbers (two layout passes: entries change pagination).
/// Answers the table when it stays as it is ([`toc_is_loose`]).
pub fn update_toc(s: &mut Session) -> Result<Left, CmdError> {
    let Some((start, end)) = toc_range(s) else { return Ok(Left::new()) };
    if toc_is_loose(s, (start, end)) {
        return Ok(vec![CONTENTS]);
    }
    let levels = toc_levels(s, start);
    // Another program's field begins in the first entry where the table has no heading: that one is
    // written anew too, with the field in it.
    let first = s.doc.body.get(start).and_then(|b| b.as_para()).filter(|p| p.props.style.as_deref().is_some_and(|id| s.doc.styles.is_toc_entry(id)));
    let field = first.and_then(|p| p.objects.iter().find(|o| is_toc(o)).cloned());
    let top = if field.is_some() { start } else { start + 1 };
    for i in (top..=end).rev() {
        s.doc.remove_block(StoryRef::Body, &Path::top(i))?;
    }
    let width = super::page::sect(s).text_width();
    let entries = headings(s, levels);
    // A heading typed after a manual page break starts with that break; its page is where the
    // text after the break lands, so look the page up past any leading breaks.
    let leads: Vec<usize> =
        entries.iter().map(|h| s.doc.para(StoryRef::Body, &h.path).map_or(0, |p| p.text.bytes().take_while(|b| *b == 0x0C).count())).collect();
    for pass in 0..2 {
        // Pass 1 lays out with the entries in place, so headings below the TOC sit `entries.len()`
        // blocks further down and their pages account for the TOC's own length.
        s.touch();
        let l = s.layout();
        if pass == 1 {
            // Replace the page numbers now that the entries exist.
            for _ in 0..entries.len() {
                s.doc.remove_block(StoryRef::Body, &Path::top(top))?;
            }
        }
        let shift = if pass == 0 { 0 } else { entries.len() };
        for (k, h) in entries.iter().enumerate() {
            let target = Path::top(h.path.last() + if h.path.last() >= top { shift } else { 0 });
            let off = leads.get(k).copied().unwrap_or(0);
            let page = l.caret(&Pos { story: StoryRef::Body, path: target, off }).and_then(|c| l.pages.get(c.page)).map(|pg| pg.number).unwrap_or(1);
            let style = s.doc.styles.toc_entry_id(h.level + 1);
            let leader = TabStop { pos: width - 0.5, align: TabAlign::Right, leader: TabLeader::Dot };
            // A numbered heading's entry is "number, tab, text": the text
            // starts at a left tab past the entry's indent (22 pt at level 1, 11 pt more a level).
            let (line, tabs) = match &h.number {
                Some(number) => {
                    let indent =
                        s.doc.styles.resolve_para(&kition_doc_doc::ParaProps { style: Some(style.clone()), ..Default::default() }).indent_left;
                    let at = indent + 22.0 + 11.0 * f32::from(h.level);
                    (format!("{number}\t{}\t{page}", h.text), vec![TabStop { pos: at, align: TabAlign::Left, leader: TabLeader::None }, leader])
                }
                None => (format!("{}\t{page}", h.text), vec![leader]),
            };
            let mut para = Paragraph::with_text(&line, CharProps::default()).styled(&style);
            para.props.tabs = Some(tabs);
            if k == 0
                && let Some(field) = &field
            {
                para.insert_object(0, field.clone(), &CharProps::default())?;
            }
            s.doc.insert_block(StoryRef::Body, &Path::top(top + k), Block::Para(para))?;
        }
    }
    if entries.is_empty()
        && let Some(field) = field
    {
        let mut para = Paragraph::new().styled(&s.doc.styles.toc_entry_id(1));
        para.insert_object(0, field, &CharProps::default())?;
        s.doc.insert_block(StoryRef::Body, &Path::top(top), Block::Para(para))?;
    }
    s.touch();
    Ok(Left::new())
}

fn note(s: &mut Session, v: &Value, kind: NoteKind) -> CmdResult {
    let text = p::str(v, "text").unwrap_or("").to_string();
    super::check_text(&text, false)?;
    let (pk, style, refstyle) = match kind {
        NoteKind::Footnote => (PartKind::Footnote, "FootnoteText", "FootnoteReference"),
        NoteKind::Endnote => (PartKind::Endnote, "EndnoteText", "EndnoteReference"),
    };
    let mut para = Paragraph::new().styled(style);
    let id = s.doc.add_part(pk, Vec::new());
    para.insert_object(
        0,
        InlineObject::NoteRef { kind, id, custom: String::new() },
        &CharProps { style: Some(refstyle.into()), ..Default::default() },
    )?;
    let len = para.len();
    para.insert_text(len, &format!(" {text}"), &CharProps::default())?;
    s.doc.set_story(StoryRef::Part(id), vec![para_block(para)])?;
    // A note says something about the selected text: the text stays, the reference after it.
    let at = super::after_selection(s);
    let after = s.doc.insert_object(
        &at,
        InlineObject::NoteRef { kind, id, custom: String::new() },
        &CharProps { style: Some(refstyle.into()), ..Default::default() },
    )?;
    if text.is_empty() {
        // The caret moves into the new note to write it; leaving the note (Close
        // Header and Footer) comes back to just after its reference.
        s.body_return = Some(after).filter(|p| p.story == StoryRef::Body);
        s.sel = Selection::caret(s.doc.end_of(StoryRef::Part(id)));
    } else {
        // The note is written already: the caret goes on in the text after its reference.
        s.sel = Selection::caret(after);
    }
    Ok(json!({"id": id}))
}

fn note_refs(s: &Session) -> Vec<Pos> {
    let mut v = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        for o in p.object_offsets() {
            if matches!(p.object_at(o), Some(InlineObject::NoteRef { .. })) {
                v.push(Pos { story: StoryRef::Body, path: path.clone(), off: o });
            }
        }
    }
    v
}

fn caption(s: &mut Session, v: &Value) -> CmdResult {
    let label = p::str(v, "label").unwrap_or("Figure").to_string();
    let text = p::str(v, "text").unwrap_or("").to_string();
    super::check_text(&label, false)?;
    super::check_text(&text, false)?;
    // Number = existing captions with this label before the caret + 1.
    let caret = s.sel.focus.clone();
    let n = s
        .doc
        .para_paths(StoryRef::Body)
        .into_iter()
        .filter(|q| *q < caret.path)
        .filter(|q| s.doc.para(StoryRef::Body, q).is_some_and(|p| p.props.style.as_deref() == Some("Caption") && p.text.starts_with(&label)))
        .count()
        + 1;
    let f = s.sel.focus.clone();
    let len = s.doc.para_at(&f).map(|p| p.len()).unwrap_or(0);
    let at = Pos { off: len, ..f };
    let new = s.doc.split_paragraph(&at)?;
    let para = s.doc.para_mut(new.story, &new.path)?;
    para.props = kition_doc_doc::ParaProps { style: Some("Caption".into()), ..Default::default() };
    para.mark = CharProps::default();
    let base = format!("{label} ");
    para.insert_text(0, &base, &CharProps::default())?;
    para.insert_object(
        base.len(),
        InlineObject::Field {
            instr: format!("SEQ {label} \\* ARABIC"),
            result: n.to_string(),
            locked: false,
            code_runs: Vec::new(),
            code_fields: Vec::new(),
        },
        &CharProps::default(),
    )?;
    let end = para.len();
    if !text.is_empty() {
        para.insert_text(end, &format!(": {text}"), &CharProps::default())?;
    }
    let off = para.len();
    s.sel = Selection::caret(Pos { off, ..new });
    sel_result(s)
}

/// Update fields in the body: dates, SEQ numbering, cross-references, citations, the lists made from
/// fields, TOC.
pub fn update_fields(s: &mut Session) -> Result<Left, CmdError> {
    update_results(s)?;
    let mut left = super::citations::update_citations(s)?;
    left.extend(update_toc(s)?);
    Ok(left)
}

/// The same for `code`, a field just put in the text, and those that count with it. The citations and the
/// lists follow only where it is one: what a person wrote in an index stays until an update is asked for.
pub fn field_added(s: &mut Session, code: &str) -> Result<(), CmdError> {
    if matches!(kition_doc_layout::fields::field_name(code).as_str(), "CITATION" | "TOC") || ListField::of(code).is_some() {
        return update_fields(s).map(drop);
    }
    update_results(s)
}

/// The results of the fields in the body that show one: dates, SEQ numbering, cross-references.
fn update_results(s: &mut Session) -> Result<(), CmdError> {
    let mut seq: std::collections::HashMap<String, u32> = Default::default();
    let mut pages: std::collections::HashMap<String, u32> = Default::default();
    for (name, pos) in s.doc.bookmarks() {
        let l = s.layout();
        let page = l.caret(&pos).and_then(|c| l.pages.get(c.page)).map(|p| p.number).unwrap_or(1);
        pages.entry(name).or_insert(page);
    }
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        if !p.objects.iter().any(|o| matches!(o, InlineObject::Field { .. })) {
            continue;
        }
        let mut updates: Vec<(usize, String)> = Vec::new();
        for (k, o) in p.objects.iter().enumerate() {
            let InlineObject::Field { instr, locked: false, .. } = o else { continue };
            // A table formula, computed again from its table's cells (in document order, so a
            // total sees the subtotals above it already updated).
            if instr.trim_start().starts_with('=') {
                if let Some((tp, r, c)) = path.cell()
                    && let Some(t) = s.doc.table(StoryRef::Body, &tp)
                    && let Ok(value) = super::table_formula::evaluate(instr, t, r, c)
                {
                    updates.push((k, value));
                }
                continue;
            }
            let name = kition_doc_layout::fields::field_name(instr);
            match name.as_str() {
                "DATE" | "TIME" | "CREATEDATE" | "SAVEDATE" | "PRINTDATE" => {
                    let pic = date_picture(instr).unwrap_or_else(|| if name == "TIME" { "h:mm am/pm".into() } else { "M/d/yyyy".into() });
                    updates.push((k, super::insert::format_date(&pic)));
                }
                "SEQ" => {
                    let id = instr.split_whitespace().nth(1).unwrap_or("").to_string();
                    let n = seq.entry(id).or_insert(0);
                    *n += 1;
                    updates.push((k, n.to_string()));
                }
                "REF" | "PAGEREF" => {
                    let target = instr.split_whitespace().nth(1).unwrap_or("");
                    let r = match name.as_str() {
                        "PAGEREF" => pages.get(target).map(u32::to_string),
                        _ if super::above_below::asks(instr) => {
                            let at = Pos { story: StoryRef::Body, path: path.clone(), off: p.object_offsets().get(k).copied().unwrap_or(0) };
                            let marked = s.doc.bookmarks().into_iter().find(|(name, _)| name == target);
                            marked.map(|(_, pos)| super::above_below::word(&s.doc, &at, p.props_of_char(at.off), &pos).to_string())
                        }
                        _ => bookmark_text(&s.doc, target),
                    };
                    if let Some(r) = r {
                        updates.push((k, r));
                    }
                }
                "TITLE" => updates.push((k, s.doc.properties.title.clone())),
                "AUTHOR" => updates.push((k, s.doc.properties.author.clone())),
                "NUMWORDS" => updates.push((k, s.doc.word_count().to_string())),
                _ => {}
            }
        }
        if updates.is_empty() {
            continue;
        }
        let para = s.doc.para_mut(StoryRef::Body, &path)?;
        for (k, r) in updates {
            if let Some(InlineObject::Field { result, .. }) = para.objects.get_mut(k) {
                *result = r;
            }
        }
        para.touch();
    }
    Ok(())
}

/// A field's `\@` date picture: the quoted text after it (switches may follow), or one word.
pub fn date_picture(instr: &str) -> Option<String> {
    let rest = instr.split_once("\\@")?.1.trim_start();
    let pic = match rest.strip_prefix('"') {
        Some(q) => q.split('"').next().unwrap_or(""),
        None => rest.split_whitespace().next().unwrap_or(""),
    };
    (!pic.is_empty()).then(|| pic.to_string())
}

/// The text a bookmark marks (field results included), up to its end in the same paragraph or
/// the paragraph's end. `None` when there is no such bookmark.
pub fn bookmark_text(doc: &kition_doc_doc::Document, name: &str) -> Option<String> {
    let (_, start) = doc.bookmarks().into_iter().find(|(n, _)| n == name)?;
    let para = doc.para(start.story, &start.path)?;
    let end = para
        .object_offsets()
        .into_iter()
        .find(|o| *o > start.off && matches!(para.object_at(*o), Some(InlineObject::BookmarkEnd { name: n }) if n == name))
        .unwrap_or(para.len());
    Some(doc.copy_range(&start, &Pos { off: end, ..start.clone() }).plain_text().trim().to_string())
}
