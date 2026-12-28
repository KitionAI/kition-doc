//! Command implementations, one module per area. Each module exposes `specs()`.

pub mod anchors;
pub mod caret;
pub mod cells;
pub mod citations;
pub mod column;
pub mod content;
pub mod design;
pub mod draw;
pub mod drawing;
mod drawing_lists;
pub mod edit;
pub mod equation;
pub mod family;
pub mod file;
pub mod fmt_revisions;
pub mod format;
pub mod forms;
pub mod ink;
pub mod insert;
pub mod inspector;
pub mod lists;
pub mod mailings;
pub mod objects;
pub mod page;
pub mod para;
pub mod paste;
pub mod presence;
pub mod references;
pub mod review;
pub mod speech;
pub mod table;
pub mod table_draw;
pub mod table_formula;
pub mod table_style;
pub mod text;
pub mod tools;
pub mod view;

use kition_doc_doc::props::CharProps;
use kition_doc_doc::{Pos, Revision, RevisionKind, StoryRef};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, Registry, Session};

/// The full registry.
pub fn registry() -> Registry {
    let mut v = Vec::new();
    v.extend(text::specs());
    v.extend(caret::specs());
    v.extend(column::specs());
    v.extend(edit::specs());
    v.extend(paste::specs());
    v.extend(format::specs());
    v.extend(para::specs());
    v.extend(lists::specs());
    v.extend(inspector::specs());
    v.extend(view::specs());
    v.extend(insert::specs());
    v.extend(equation::specs());
    v.extend(page::specs());
    v.extend(table::specs());
    v.extend(table_style::specs());
    v.extend(table_draw::specs());
    v.extend(review::specs());
    v.extend(presence::specs());
    v.extend(anchors::specs());
    v.extend(file::specs());
    v.extend(design::specs());
    v.extend(references::specs());
    v.extend(mailings::specs());
    v.extend(citations::specs());
    v.extend(objects::specs());
    v.extend(drawing::specs());
    v.extend(draw::specs());
    v.extend(ink::specs());
    v.extend(tools::specs());
    v.extend(speech::specs());
    v.extend(forms::specs());
    Registry::new(v)
}

/// Parse a position from JSON (`{"story":"body","path":[0],"off":3}` or `{"block":0,"off":3}`).
/// `off` counts characters into the paragraph's text as reads give it (comment markers are none);
/// the position answered holds the byte offset the document keeps.
pub fn parse_pos(doc: &kition_doc_doc::Document, v: &Value) -> Option<Pos> {
    let pos = match serde_json::from_value::<Pos>(v.clone()) {
        Ok(p) => p,
        Err(_) => {
            let block = v.get("block")?.as_u64()? as usize;
            let off = v.get("off").and_then(Value::as_u64).unwrap_or(0) as usize;
            Pos::body(block, off)
        }
    };
    Some(doc.pos_from_scalars(pos))
}

/// A position as commands and readouts give it: `off` in characters, not bytes, comment markers
/// left out.
pub fn pos_json(doc: &kition_doc_doc::Document, p: &Pos) -> Value {
    serde_json::to_value(doc.pos_to_scalars(p)).unwrap_or(Value::Null)
}

/// How a position is written, for the errors that refuse one.
pub const POS_FORM: &str =
    r#"{"block": 0, "off": 3}, {"para": "<paragraph id>", "off": 3} or {"story": "body", "path": [0], "off": 3} (`off` counts characters from 0)"#;

/// The position parameter `name` of `command`, or why it is none: unreadable, naming a paragraph
/// id the document does not have, or past its paragraph's end (said in characters). `None` when
/// it is not given. A path or block that names no paragraph is left to the command to clamp.
pub fn pos_param(s: &Session, v: &Value, command: &str, name: &str) -> Result<Option<Pos>, CmdError> {
    let Some(value) = v.get(name).filter(|x| !x.is_null()) else { return Ok(None) };
    let wrong = |what: String| CmdError::Params(format!("{command}: `{name}` {what}; write a position as {POS_FORM}"));
    if let Some(id) = value.get("para").and_then(Value::as_str) {
        return Err(wrong(format!("names paragraph `{id}`, which the document does not have")));
    }
    let pos = parse_pos(&s.doc, value).ok_or_else(|| wrong(format!("got {value}")))?;
    // A paragraph that is not there (any more) is the nearest one, as a selection kept across
    // others' edits is.
    let Some(para) = s.doc.para_at(&pos) else { return Ok(Some(pos)) };
    let (off, len) = (para.scalar_of_byte(pos.off), para.scalar_len());
    if off > len {
        return Err(CmdError::Params(format!(
            "{command}: `{name}.off` is {off}, past the end of its paragraph, which is {len} characters long; give 0 to {len}"
        )));
    }
    Ok(Some(pos))
}

/// [`pos_param`] for a position the command needs.
pub fn required_pos(s: &Session, v: &Value, command: &str, name: &str) -> Result<Pos, CmdError> {
    pos_param(s, v, command, name)?.ok_or_else(|| CmdError::Params(format!("{command}: `{name}` is required, a position such as {POS_FORM}")))
}

/// The standard result: the selection after the command.
pub fn sel_result(s: &Session) -> CmdResult {
    Ok(json!({"anchor": pos_json(&s.doc, &s.sel.anchor), "focus": pos_json(&s.doc, &s.sel.focus)}))
}

/// Runs a command on each of `stretches` ([`Session::act_on_each`]) as on a selection of it, then
/// selects from the first one's start to the last one's end. A command of a section answers the last
/// one's, as on a selection; after a deletion the caret is where the first one was.
pub(crate) fn on_each(
    s: &mut Session,
    id: &str,
    mutates: bool,
    run: fn(&mut Session, &Value) -> CmdResult,
    v: &Value,
    stretches: &[(Pos, Pos)],
) -> CmdResult {
    let end = |s: &Session, last: &Pos| Pos { off: s.doc.para_at(last).map_or(0, |p| p.len()), ..last.clone() };
    let mut answer = Value::Null;
    if id == "paragraph.delete" {
        // From the last one back: the ones before stay where they are.
        for (first, last) in stretches.iter().rev() {
            s.sel = crate::Selection { anchor: Pos { off: 0, ..first.clone() }, focus: end(s, last) };
            answer = cells::dispatch(s, id, mutates, run, v)?;
        }
        return Ok(answer);
    }
    for (first, last) in stretches {
        s.sel = crate::Selection { anchor: Pos { off: 0, ..first.clone() }, focus: end(s, last) };
        answer = cells::dispatch(s, id, mutates, run, v)?;
    }
    if let (Some((first, _)), Some((_, last))) = (stretches.first(), stretches.last()) {
        s.sel = crate::Selection { anchor: Pos { off: 0, ..first.clone() }, focus: end(s, last) };
    }
    if family::family(id) == "section" { Ok(answer) } else { sel_result(s) }
}

/// Delete the selection (respecting track changes); returns the collapsed position.
pub fn delete_selection(s: &mut Session) -> Result<Pos, CmdError> {
    let (a, b) = s.sel.ordered();
    if a == b {
        return Ok(a);
    }
    let at = if s.doc.settings.track_changes { track_delete(s, &a, &b)? } else { s.doc.delete_range(&a, &b)? };
    s.sel = crate::Selection::caret(at.clone());
    Ok(at)
}

/// Where a command puts what belongs to the selected text and leaves that text as it is (a note's
/// reference, a citation): right after it. A selection that ends where a paragraph starts has none
/// of its text (`select.paragraph` ends so), so that is the end of the paragraph before.
pub(crate) fn after_selection(s: &Session) -> Pos {
    let (a, b) = s.sel.ordered();
    if a.path == b.path || b.off > 0 {
        return b;
    }
    match s.doc.paths_between(&a, &b).into_iter().rfind(|path| *path < b.path) {
        Some(path) => Pos { off: s.doc.para(b.story, &path).map_or(0, |p| p.len()), story: b.story, path },
        None => b,
    }
}

/// A revision record for the current author.
pub fn new_revision(s: &mut Session, kind: RevisionKind) -> u32 {
    let date = now_iso();
    if let Some((i, _)) = s.doc.revisions.iter().enumerate().rev().find(|(_, r)| r.kind == kind && r.author == s.author && r.date == date) {
        return i as u32;
    }
    s.doc.revisions.push(Revision { kind, author: s.author.clone(), date });
    (s.doc.revisions.len() - 1) as u32
}

/// Whether the paragraph at `path` is followed by another paragraph in the same container (so
/// its paragraph mark can be removed by joining the two).
pub fn has_next_para(s: &Session, story: StoryRef, path: &kition_doc_doc::Path) -> bool {
    matches!(s.doc.block(story, &path.with_last(path.last().saturating_add(1))), Some(kition_doc_doc::Block::Para(_)))
}

/// Remove the paragraph mark of the paragraph at `path`: the next paragraph in the same container
/// joins it. The joined paragraph keeps this paragraph's properties and ends with the next one's
/// mark (and that mark's revisions). Returns `false`, changing nothing, when no paragraph follows
/// in the container (a story's or cell's last mark can't be removed).
pub fn join_next_para(s: &mut Session, story: StoryRef, path: &kition_doc_doc::Path) -> Result<bool, CmdError> {
    if !has_next_para(s, story, path) {
        return Ok(false);
    }
    let next = path.with_last(path.last().saturating_add(1));
    let len = s.doc.para(story, path).map(|p| p.len()).unwrap_or(0);
    let revs = s.doc.para(story, &next).map(|p| (p.mark.ins, p.mark.del)).unwrap_or_default();
    s.doc.delete_range(&Pos { story, path: path.clone(), off: len }, &Pos { story, path: next, off: 0 })?;
    let p = s.doc.para_mut(story, path)?;
    (p.mark.ins, p.mark.del) = revs;
    p.touch();
    Ok(true)
}

/// Tracked deletion: own insertions are removed, other text is marked deleted.
pub(crate) fn track_delete(s: &mut Session, a: &Pos, b: &Pos) -> Result<Pos, CmdError> {
    let rid = new_revision(s, RevisionKind::Delete);
    let author = s.author.clone();
    // Remove text this author inserted (it never existed for the reader); mark the rest. The one end
    // of a field whose other end is outside stays, as without tracking.
    let field_ends = s.doc.cut_field_ends(a, b);
    let paths = s.doc.paths_between(a, b);
    for path in paths.iter().rev() {
        let Some(p) = s.doc.para(a.story, path) else { continue };
        let from = if *path == a.path { a.off } else { 0 };
        let to = if *path == b.path { b.off } else { p.len() };
        let stay: Vec<usize> = field_ends.iter().filter(|at| at.path == *path).map(|at| at.off).collect();
        // Text already deleted keeps its deletion (and its author).
        let ranges: Vec<(usize, usize, bool)> = p
            .run_ranges()
            .filter(|(r, c)| r.end > from && r.start < to && c.del.is_none())
            .map(|(r, c)| {
                let own = c.ins.and_then(|i| s.doc.revisions.get(i as usize)).is_some_and(|rv| rv.author == author);
                (r.start.max(from), r.end.min(to), own)
            })
            .flat_map(|(x, y, own)| around(x, y, &stay).into_iter().map(move |(x, y)| (x, y, own)))
            .collect();
        let para = s.doc.para_mut(a.story, path)?;
        for (x, y, own) in ranges.into_iter().rev() {
            if own {
                para.delete(x, y)?;
            } else {
                para.format(x, y, &|c| c.del = Some(rid))?;
            }
        }
        // The paragraph mark is inside the range unless this is its last paragraph. Like text,
        // a mark this author inserted is removed (the paragraphs join again), any other is
        // marked deleted; one already deleted keeps its deletion. Done after the text so a join
        // can't pull the next paragraph's text into this one's range.
        if *path != b.path && has_next_para(s, a.story, path) {
            let (ins, del) = s.doc.para(a.story, path).map(|p| (p.mark.ins, p.mark.del)).unwrap_or_default();
            if del.is_none() {
                let own = ins.and_then(|i| s.doc.revisions.get(i as usize)).is_some_and(|rv| rv.author == author);
                if own {
                    join_next_para(s, a.story, path)?;
                } else {
                    let p = s.doc.para_mut(a.story, path)?;
                    p.mark.del = Some(rid);
                    p.touch();
                }
            }
        }
    }
    Ok(a.clone())
}

/// What `x..y` of a paragraph's text is without the objects at `stay`, in order.
fn around(x: usize, y: usize, stay: &[usize]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = x;
    for &at in stay.iter().filter(|at| (x..y).contains(at)) {
        out.push((from, at));
        from = at + kition_doc_doc::para::OBJ.len_utf8();
    }
    out.push((from, y));
    out.retain(|(x, y)| x < y);
    out
}

/// The formatting `text` written in the place of `a..b` takes: that of the text it replaces
/// ([`kition_doc_doc::Paragraph::props_of_replaced`]), else what typing there would get.
pub fn replacing_props(s: &Session, a: &Pos, b: &Pos) -> CharProps {
    let replaced = s.doc.paths_between(a, b).into_iter().find_map(|path| {
        let p = s.doc.para(a.story, &path)?;
        let from = if path == a.path { a.off } else { 0 };
        let to = if path == b.path { b.off } else { p.len() };
        p.props_of_replaced(from..to)
    });
    replaced
        .or_else(|| s.doc.para_at(a).map(|p| if a.off < p.len() { p.props_of_text(a.off) } else { p.continuing_props(a.off) }))
        .unwrap_or_default()
}

/// The look of the letter a drop cap makes large, when text written in the place of `a..b` takes that
/// letter away: the first letter of the new text has it ([`dress_drop_cap`]).
fn replaced_drop_cap(s: &Session, a: &Pos, b: &Pos) -> Option<CharProps> {
    let p = s.doc.para_at(a).filter(|_| a != b && a.off == 0 && !s.doc.settings.track_changes)?;
    p.drop_cap_letter().map(|letter| p.props_of_char(letter.start).clone())
}

/// Gives the first letter of the paragraph at `at` the `look` of the drop cap it takes the place of.
fn dress_drop_cap(s: &mut Session, at: &Pos, look: Option<CharProps>) -> Result<(), CmdError> {
    let Some(look) = look else { return Ok(()) };
    let p = s.doc.para_mut(at.story, &at.path)?;
    if let Some(letter) = p.drop_cap_letter() {
        p.format(letter.start, letter.end, &|c| {
            *c = CharProps { link: c.link.clone(), sdt: c.sdt.clone(), control: c.control, ins: None, del: None, fmt_change: None, ..look.clone() }
        })?;
    }
    Ok(())
}

/// Insert typed text at the caret (replacing the selection), with pending formatting and track
/// changes. Text an agent gives for a stretch of one paragraph leaves the runs at its ends whose
/// words stay as they are ([`kition_doc_doc::Paragraph::changed_by`]).
pub fn type_text(s: &mut Session, text: &str) -> Result<(), CmdError> {
    write_over(s, text, split_para)
}

/// Writes `text` in the place of the selected match of a search: in the match's formatting, whatever
/// a person chose at the caret, and a paragraph for each paragraph separator, in a list too.
pub(crate) fn replace_text(s: &mut Session, text: &str) -> Result<(), CmdError> {
    s.pending = None;
    write_over(s, text, break_para)
}

/// How a paragraph separator in a text makes a paragraph.
type Split = fn(&mut Session, &Pos) -> Result<Pos, CmdError>;

/// Check plain text before replacing anything. Typing turns a vertical tab into a line break.
fn check_text(text: &str, typing: bool) -> Result<(), CmdError> {
    use kition_doc_doc::para::{COLUMN_BREAK, PAGE_BREAK};
    let allowed = |c| kition_doc_docx::xml_char_ok(c) || matches!(c, PAGE_BREAK | COLUMN_BREAK) || (typing && c == '\u{b}');
    if let Some(c) = text.chars().find(|&c| !allowed(c)) {
        return Err(unwritable_character(c));
    }
    Ok(())
}

fn unwritable_character(c: char) -> CmdError {
    CmdError::Params(format!("A .docx cannot hold U+{:04X}. Remove that character and try again.", u32::from(c)))
}

fn write_over(s: &mut Session, text: &str, split: Split) -> Result<(), CmdError> {
    check_text(text, true)?;
    let (a, b) = s.sel.ordered();
    if a != b
        && a.path == b.path
        && !s.by_person()
        && !text.contains(['\r', '\u{2029}'])
        && let Some(p) = s.doc.para_at(&a)
    {
        let given = text.replace('\u{000B}', "\n");
        let (old, new) = p.changed_by(a.off..b.off, &given);
        let after = b.off - old.end;
        if old != (a.off..b.off) {
            s.sel = crate::Selection { anchor: Pos { off: old.start, ..a.clone() }, focus: Pos { off: old.end, ..a } };
            write_text(s, given.get(new).unwrap_or_default(), split)?;
            s.sel = crate::Selection::caret(Pos { off: s.sel.focus.off + after, ..s.sel.focus.clone() });
            return Ok(());
        }
    }
    write_text(s, text, split)
}

fn write_text(s: &mut Session, text: &str, split: Split) -> Result<(), CmdError> {
    let (a, b) = s.sel.ordered();
    // Formatting a person chose before typing goes first.
    let mut props = if a == b || s.pending.is_some() { s.typing_props() } else { replacing_props(s, &a, &b) };
    let letter = if s.pending.is_some() { None } else { replaced_drop_cap(s, &a, &b) };
    delete_selection(s)?;
    // Typed text is new: never deleted, and not a formatting change of the text around it.
    props.fmt_change = None;
    if s.doc.settings.track_changes {
        props.ins = Some(new_revision(s, RevisionKind::Insert));
        props.del = None;
    } else {
        props.ins = None;
        props.del = None;
    }
    let mut at = s.sel.focus.clone();
    let mut first = true;
    for part in text.split(['\r', '\u{2029}']) {
        if !first {
            at = split(s, &at)?;
        }
        first = false;
        let part = part.replace('\u{000B}', "\n");
        if !part.is_empty() {
            let end = s.doc.insert_text(&at, &part, &props)?;
            forms::has_words(&mut s.doc, &at, &end);
            at = end;
        }
    }
    dress_drop_cap(s, &a, letter)?;
    s.sel = crate::Selection::caret(at);
    s.goal_x = None;
    Ok(())
}

/// Take a paragraph out of its list as Enter or Backspace does when it ends a list: a
/// "List Paragraph" goes back to Normal; any other style keeps itself with numbering switched off.
pub fn leave_list(para: &mut kition_doc_doc::Paragraph) {
    if para.props.style.as_deref() == Some("ListParagraph") {
        para.props.style = None;
        para.props.numbering = None;
    } else {
        // `num: 0` overrides numbering a style may carry.
        para.props.numbering = Some(kition_doc_doc::props::NumRef { num: 0, level: 0 });
    }
    para.props.indent_left = None;
    para.props.indent_first = None;
    para.touch();
}

/// Split the paragraph at `at` like Enter does: an empty list paragraph leaves the list, the
/// next paragraph gets the style's "next" style when Enter is at the end.
pub fn split_para(s: &mut Session, at: &Pos) -> Result<Pos, CmdError> {
    // `num: 0` means "explicitly not in a list", so it isn't a list item.
    let empty_item = s.doc.para_at(at).filter(|p| p.is_empty()).and_then(|p| p.props.numbering).filter(|n| n.num != 0);
    if let Some(n) = empty_item {
        // Enter on an empty list item: a nested item moves up a level, a top-level one ends
        // the list.
        let para = s.doc.para_mut(at.story, &at.path)?;
        if n.level > 0 {
            para.props.numbering = Some(kition_doc_doc::props::NumRef { num: n.num, level: n.level - 1 });
            para.touch();
        } else {
            leave_list(para);
        }
        return Ok(at.clone());
    }
    break_para(s, at)
}

/// Two paragraphs of the one at `at`, as [`split_para`] makes them, whatever the paragraph is.
fn break_para(s: &mut Session, at: &Pos) -> Result<Pos, CmdError> {
    let (at_end, style) = match s.doc.para_at(at) {
        Some(p) => (at.off >= p.len(), p.props.style.clone()),
        None => return Err(CmdError::Failed("no paragraph at caret".into())),
    };
    let mark_revs = s.doc.para_at(at).map(|p| (p.mark.ins, p.mark.del)).unwrap_or_default();
    let new = s.doc.split_paragraph(at)?;
    if at_end && let Some(st) = style.as_deref() {
        let next = s.doc.styles.get(st).and_then(|x| x.next.clone());
        if let Some(n) = next
            && n != st
        {
            let p = s.doc.para_mut(new.story, &new.path)?;
            p.props.style = Some(n);
            p.props.numbering = None;
            // A heading's character formatting doesn't carry into body text.
            p.mark = CharProps::default();
        }
    }
    // The new break is a tracked insertion or none, and not the one a revision marked: that one
    // moved on.
    let inserted = s.doc.settings.track_changes.then(|| new_revision(s, RevisionKind::Insert));
    let p = s.doc.para_mut(at.story, &at.path)?;
    (p.mark.ins, p.mark.del) = (inserted, None);
    // The paragraph after the split ends with the original mark: it keeps that mark's
    // revisions, never those of the text at the split point (which would credit the split
    // to the author who inserted that text).
    let t = s.doc.para_mut(new.story, &new.path)?;
    (t.mark.ins, t.mark.del) = mark_revs;
    Ok(new)
}

/// ISO-8601 timestamp (UTC, seconds) for `secs` since the Unix epoch.
pub fn iso_from_unix_secs(secs: u64) -> String {
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    let t = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", t / 3600, t / 60 % 60, t % 60)
}

/// Seconds since the Unix epoch (UTC), from the SDK's clock (platform E24): `SOURCE_DATE_EPOCH` when
/// it is set (reproducible headless builds), else the system clock, or the browser's on the web. A
/// clock before 1970 is 0.
pub fn now_unix() -> u64 {
    u64::try_from(kition_kit::clock::now().div_euclid(1000)).unwrap_or(0)
}

/// Milliseconds on the wall clock (the browser's on the web): how far apart two presses were, to
/// tell a double click from two clicks. Never `SOURCE_DATE_EPOCH`; 0 when there is no clock.
pub fn clock_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let ms = js_sys::Date::now();
        if ms.is_finite() { ms } else { 0.0 }
    }
}

/// Seconds since the Unix epoch of an ISO 8601 time (`2026-05-04T10:30:00Z`, `…+08:00`,
/// `…-0530`, or without a zone, read as UTC; fractions of a second dropped); `None` when it is none.
pub fn unix_from_iso(iso: &str) -> Option<i64> {
    let iso = iso.trim();
    let num = |from: usize, to: usize| -> Option<i64> {
        let part = iso.get(from..to)?;
        part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok()).flatten()
    };
    if iso.get(4..5)? != "-" || iso.get(7..8)? != "-" || !matches!(iso.get(10..11)?, "T" | "t" | " ") {
        return None;
    }
    let (y, mo, d, h, mi) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?);
    let (sec, mut rest) = if iso.get(16..17) == Some(":") { (num(17, 19)?, iso.get(19..)?) } else { (0, iso.get(16..)?) };
    if let Some(frac) = rest.strip_prefix('.') {
        rest = frac.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let zone = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.get(..1)? {
                "+" => 1,
                "-" => -1,
                _ => return None,
            };
            let digits: String = rest.get(1..)?.chars().filter(|c| *c != ':').collect();
            if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let (zh, zm): (i64, i64) = (digits.get(..2)?.parse().ok()?, digits.get(2..)?.parse().ok()?);
            sign * (zh * 3600 + zm * 60)
        }
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    // Days from the civil date (the inverse of `civil_from_days`, Howard Hinnant's algorithm).
    let y = if mo <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + h * 3600 + mi * 60 + sec - zone)
}

/// How far the local time zone is ahead of UTC at `unix` (seconds), from the SDK's clock: the
/// browser's zone on the web; UTC elsewhere (the headless kit names no zone).
pub fn local_offset_secs(unix: i64) -> i64 {
    i64::from(kition_kit::clock::local_offset(unix.saturating_mul(1000))) * 60
}

/// The local wall-clock time of UTC time `utc`, written as WordprocessingML writes a comment's
/// `w:date` (ISO 8601 with a `Z`, the local time's digits); `utc` itself when it is no time.
pub fn local_time(utc: &str) -> String {
    match unix_from_iso(utc) {
        Some(unix) => {
            let local = unix + local_offset_secs(unix);
            u64::try_from(local).map(iso_from_unix_secs).unwrap_or_else(|_| utc.to_owned())
        }
        None => utc.to_owned(),
    }
}

/// ISO-8601 timestamp (UTC, seconds).
pub fn now_iso() -> String {
    iso_from_unix_secs(now_unix())
}

/// Days since 1970-01-01 → (year, month, day) (Howard Hinnant's algorithm).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Story given in params (`"story": "body"` / `{"part": 3}`), else (left out or `null`) the
/// caret's. A story given in another form is refused, saying what was given and the forms, rather
/// than read as the caret's.
pub fn story_param(s: &Session, v: &Value) -> Result<StoryRef, CmdError> {
    match v.get("story") {
        None | Some(Value::Null) => Ok(s.sel.focus.story),
        Some(x) => serde_json::from_value(x.clone()).map_err(|_| {
            CmdError::Params(format!("`story` is \"body\" or {{\"part\": n}} (a header, footer, note, comment or text box story); got {x}"))
        }),
    }
}

#[cfg(test)]
mod iso_tests {
    use super::iso_from_unix_secs;

    #[test]
    fn reads_iso_times_in_any_zone() {
        use super::unix_from_iso;
        assert_eq!(unix_from_iso("2025-10-10T07:53:05Z"), Some(1_760_082_785));
        assert_eq!(unix_from_iso("2025-10-10T15:53:05+08:00"), Some(1_760_082_785));
        assert_eq!(unix_from_iso("2025-10-10T02:23:05-0530"), Some(1_760_082_785));
        assert_eq!(unix_from_iso("2025-10-10T07:53:05.250Z"), Some(1_760_082_785));
        assert_eq!(unix_from_iso("2025-10-10T07:53Z"), Some(1_760_082_780));
        assert_eq!(unix_from_iso("2024-02-29T00:00:00"), Some(1_709_164_800));
        assert_eq!(unix_from_iso("1970-01-01T00:00:00Z"), Some(0));
        for bad in ["", "yesterday", "2025-13-01T00:00:00Z", "2025-10-10", "2025-10-10T07:53:05+8"] {
            assert_eq!(unix_from_iso(bad), None, "{bad}");
        }
        assert_eq!(super::local_time("2025-10-10T07:53:05Z"), "2025-10-10T07:53:05Z", "UTC off the web");
        assert_eq!(super::local_time("soon"), "soon");
    }

    #[test]
    fn formats_epoch_and_known_timestamps() {
        assert_eq!(iso_from_unix_secs(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_unix_secs(1_760_082_785), "2025-10-10T07:53:05Z");
    }

    #[test]
    fn formats_leap_day_and_year_end() {
        assert_eq!(iso_from_unix_secs(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(iso_from_unix_secs(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso_from_unix_secs(1_735_689_599), "2024-12-31T23:59:59Z");
    }
}

#[cfg(test)]
mod title_tests {
    use std::collections::BTreeMap;

    /// Titles two commands still share in one place (`location`), each pair a known overlap to
    /// resolve on its own; the list only shrinks.
    const SHARED: &[(&str, &str, [&str; 2])] = &[
        ("Home › Styles", "Styles Pane", ["style.pane", "view.stylesPane"]),
        ("Insert › Pages", "Page Break", ["page.insertBreak", "text.pageBreak"]),
    ];

    /// No two commands show the same title in one place of the editor (a ribbon group, a
    /// Backstage page, the agents' list): the person or agent could not tell them apart.
    #[test]
    fn no_two_commands_share_a_title_in_one_place() {
        let registry = super::registry();
        let mut by: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
        for spec in registry.all() {
            by.entry((spec.location, spec.label)).or_default().push(spec.id);
        }
        let mut shared: Vec<(&str, &str, Vec<&str>)> = by
            .into_iter()
            .filter(|(_, ids)| ids.len() > 1)
            .map(|((location, label), mut ids)| {
                ids.sort_unstable();
                (location, label, ids)
            })
            .collect();
        shared.sort();
        let known: Vec<(&str, &str, Vec<&str>)> = SHARED.iter().map(|(location, label, ids)| (*location, *label, ids.to_vec())).collect();
        assert_eq!(shared, known, "titles shared in one place");
    }

    /// The agents' read of the document (`file.inspect`, a shared id in every kit) and the
    /// Backstage feature that finds and removes hidden content (`file.removeHiddenContent`,
    /// "Inspect Document" as people know it) have titles of their own.
    #[test]
    fn describe_and_inspect_document_are_two_titles() {
        let registry = super::registry();
        let title = |id: &str| registry.get(id).map(|spec| spec.label);
        assert_eq!(title("file.inspect"), Some("Describe Document"));
        assert_eq!(title("file.removeHiddenContent"), Some("Inspect Document"));
        let inspect = registry.all().iter().filter(|spec| spec.label == "Inspect Document").map(|spec| spec.id).collect::<Vec<_>>();
        assert_eq!(inspect, ["file.removeHiddenContent"], "one command is Inspect Document");
    }
}
