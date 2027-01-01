//! The fields of the recipient beside the text of a letter: in its notes, the headers and footers that it shows, its
//! comments, and the text boxes and notes in these. A merge fills only the plainest there, and stops for any other. What
//! no page shows ([`Placed::shows`]) stays as it is.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use kition_doc_doc::para::InlineObject;
use kition_doc_doc::props::{CharProps, VMerge};
use kition_doc_doc::table::{Cell, Row};
use kition_doc_doc::{Block, Document, Paragraph, PartKind, StoryRef, StyleSheet, WrapperKind};

use super::{argument, eval, mergefield_name, quote};
use crate::{CmdError, Session};

const NAMES: [&str; 9] = ["MERGEFIELD", "MERGEBARCODE", "ADDRESSBLOCK", "GREETINGLINE", "MERGEREC", "MERGESEQ", "SKIPIF", "NEXT", "NEXTIF"];

/// The most bytes that the values beside the text may take: as many as a part of a Word file may have.
const MAX_VALUES: usize = 256 << 20;

/// How a merge fills the fields of a place.
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Fill {
    /// For each letter, with the value of its recipient.
    Each,
    /// Once for all letters, with the value that all recipients have.
    Once,
    Never,
}

/// The name of the field with the code `instr`.
pub(super) fn name(instr: &str) -> &str {
    instr.trim_start().split(|c: char| c.is_whitespace() || matches!(c, '"' | '\\' | '{' | '}')).next().unwrap_or_default()
}

/// Which field of the recipient has the code `instr`.
pub(super) fn of_recipient(instr: &str) -> Option<&'static str> {
    NAMES.into_iter().find(|field| name(instr).eq_ignore_ascii_case(field))
}

/// A field's `column`, as it follows the field's name in what is said of it.
pub(super) fn called(column: Option<&str>) -> String {
    column.map(|column| format!(" {}", quote(column))).unwrap_or_default().chars().take(80).collect()
}

/// Whether the `switches` of a field leave its text as the list has it: `\* MERGEFORMAT` alone does, once or more.
fn leave_the_text(mut switches: &str) -> bool {
    while let Some(word) = switches.strip_prefix("\\*") {
        let Some((_, after)) = argument(word.trim_start()).filter(|(word, _)| word.eq_ignore_ascii_case("MERGEFORMAT")) else { return false };
        switches = after;
    }
    switches.is_empty()
}

/// The fields in the code `instr` of `object`, each with its name when it is one of the recipient. The markup kept with
/// it (`props`) has those in the codes of others too, and `mailMerge.rules` writes that of a condition in braces.
fn inside(object: &InlineObject, instr: &str, props: &CharProps) -> Vec<Option<&'static str>> {
    let nested = if let InlineObject::Field { code_fields, .. } = object { &code_fields[..] } else { &[] };
    let kept = props.sdt.iter().find(|w| w.kind() == WrapperKind::Field).map_or("", |w| w.xml.as_str());
    // The first that starts there is the field itself.
    let kept = kept.split(r#"w:fldCharType="begin""#).skip(2).map(|field| {
        let code = field.split("<w:fldChar").next().unwrap_or_default().split("<w:instrText").skip(1);
        of_recipient(&code.filter_map(|text| text.split_once('>')?.1.split('<').next()).collect::<String>())
    });
    let braces = instr.split('{').skip(if name(instr).eq_ignore_ascii_case("IF") { 1 } else { usize::MAX });
    nested.iter().map(|field| of_recipient(&field.instr)).chain(kept).chain(braces.map(of_recipient)).collect()
}

/// The bytes that a field for the column `name` takes in the letters to `rows`, or why a merge does not fill it.
fn bytes_of(s: &Session, name: &str, fill: Fill, rows: &[usize]) -> Result<usize, &'static str> {
    let named: Vec<usize> = s.merge.headers.iter().enumerate().filter(|(_, header)| header.eq_ignore_ascii_case(name)).map(|(i, _)| i).collect();
    let Some((&column, others)) = named.split_first() else { return Err("the recipients have no such column") };
    let listed = |row: usize, i: usize| s.merge.rows.get(row).and_then(|row| row.get(i)).map_or("", String::as_str);
    if others.iter().any(|&other| rows.iter().any(|&row| listed(row, other) != listed(row, column))) {
        return Err("the recipients have more than one column of that name, with different values");
    }
    let first = rows.first().map_or("", |&first| listed(first, column));
    if fill == Fill::Each {
        return Ok(rows.iter().map(|&row| listed(row, column).len()).sum());
    }
    let same = rows.iter().all(|&row| listed(row, column) == first);
    same.then_some(first.len()).ok_or("the letters share their headers and footers, and the recipients do not all have the same value")
}

/// Names the first field beside the text that a merge with `rows` does not fill, though it is one of the recipient or
/// has one in its code. It says where that is, and nothing else of the document.
pub(super) fn check(s: &Session, rows: &[usize]) -> Result<(), CmdError> {
    Check { s, rows, most: MAX_VALUES, bytes: 0, judged: HashMap::new() }.all()
}

struct Check<'a> {
    s: &'a Session,
    rows: &'a [usize],
    /// The most bytes of values, and how many there are so far.
    most: usize,
    bytes: usize,
    /// What [`bytes_of`] a column was.
    judged: HashMap<(String, Fill), Result<usize, &'static str>>,
}

impl Check<'_> {
    fn all(mut self) -> Result<(), CmdError> {
        let doc = &self.s.doc;
        let (margins, (_, notes)) = (margins(doc), shown_with(doc, &doc.body));
        let mut seen = BTreeSet::new();
        for (&id, part) in &doc.parts {
            let (place, fill) = match part.kind {
                PartKind::Header if margins.contains(&id) => ("a header", Fill::Once),
                PartKind::Footer if margins.contains(&id) => ("a footer", Fill::Once),
                PartKind::Footnote if notes.contains(&id) => ("a footnote", Fill::Each),
                PartKind::Endnote if notes.contains(&id) => ("an endnote", Fill::Each),
                PartKind::Comment => ("a comment", Fill::Never),
                _ => continue,
            };
            self.story(id, place, fill)?;
            // Whose the text boxes and the notes in it are cannot be told, nor whose those in these are.
            let mut open = vec![id];
            while let Some(from) = open.pop() {
                let (boxes, notes) = shown_with(doc, blocks_of(doc, from));
                for &to in boxes.union(&notes) {
                    // A note has its own mark in it.
                    if to == from || !seen.insert(to) {
                        continue;
                    }
                    let kind = if boxes.contains(&to) { "a text box" } else { "a note" };
                    self.story(to, &format!("{kind} in {place}"), Fill::Never)?;
                    open.extend(notes.get(&to));
                }
            }
        }
        Ok(())
    }

    /// Checks the part `id`, which is `place`.
    fn story(&mut self, id: u32, place: &str, fill: Fill) -> Result<(), CmdError> {
        let doc = &self.s.doc;
        // How many fields are open: what one of them shows may run over paragraphs.
        let mut open = 0usize;
        for at in objects(blocks_of(doc, id)) {
            let (instr, plain) = match at.object {
                InlineObject::Field { instr, result, locked, .. } => (instr, open == 0 && !locked && !result.is_empty()),
                InlineObject::FieldStart { instr, .. } => {
                    open += 1;
                    (instr, false)
                }
                InlineObject::FieldEnd => {
                    open = open.saturating_sub(1);
                    continue;
                }
                _ => continue,
            };
            if !at.shows(doc) {
                continue;
            }
            let inside = inside(at.object, instr, at.p.props_of_char(at.off));
            let column = mergefield_name(instr).filter(|_| inside.is_empty());
            let field = match (of_recipient(instr), inside.iter().flatten().next()) {
                (Some(name), _) => format!("the field {name}{}", called(column.as_deref())),
                (None, Some(name)) => format!("a field with {name} in its code"),
                (None, None) => continue,
            };
            let after = instr.trim().split_once(char::is_whitespace).and_then(|(_, code)| argument(code.trim_start())).map(|(_, after)| after);
            let bytes = match column.filter(|_| plain && after.is_some_and(leave_the_text)) {
                _ if fill == Fill::Never => Err("a merge fills no field there"),
                Some(column) => *self.judged.entry((column, fill)).or_insert_with_key(|(column, _)| bytes_of(self.s, column, fill, self.rows)),
                None => Err(
                    r"there a merge fills only a MERGEFIELD on its own, without a lock or a switch but \* MERGEFORMAT, that shows text in one paragraph",
                ),
            };
            let bytes =
                bytes.map_err(|why| CmdError::Failed(format!("mail merge cannot fill {field} in {place}, paragraph {}: {why}", at.paragraph)))?;
            self.bytes = self.bytes.saturating_add(bytes);
            if self.bytes > self.most {
                let why = "mail merge cannot fill the fields in the notes, headers and footers: the values take more than";
                return Err(CmdError::Failed(format!("{why} {} MiB. Merge fewer recipients at a time (`from`, `to`)", MAX_VALUES >> 20)));
            }
        }
        Ok(())
    }
}

/// The headers and footers that the pages of `doc` show.
pub(super) fn margins(doc: &Document) -> BTreeSet<u32> {
    let ids = doc.stories_on_pages().into_iter().filter_map(|story| if let StoryRef::Part(id) = story { Some(id) } else { None });
    ids.filter(|id| doc.parts.get(id).is_some_and(|part| matches!(part.kind, PartKind::Header | PartKind::Footer))).collect()
}

fn blocks_of(doc: &Document, id: u32) -> &[Arc<Block>] {
    doc.parts.get(&id).map_or(&[], |part| &part.blocks)
}

/// An object of a letter, at `off` in the paragraph `p`.
pub(super) struct Placed<'a> {
    pub(super) object: &'a InlineObject,
    p: &'a Paragraph,
    off: usize,
    /// The number of its paragraph, counted from one.
    paragraph: usize,
    /// Whether every cell that it is in shows.
    in_view: bool,
}

impl Placed<'_> {
    /// Whether a page shows it. Only what does is looked at or filled.
    pub(super) fn shows(&self, doc: &Document) -> bool {
        self.in_view && text_shows(&doc.styles, self.p, self.off)
    }
}

/// Whether the text at `off` in `p` shows: it is not deleted, nor hidden.
fn text_shows(styles: &StyleSheet, p: &Paragraph, off: usize) -> bool {
    let props = p.props_of_char(off);
    props.del.is_none() && !styles.resolve_char(p.props.style.as_deref(), props).hidden
}

/// Whether `row` shows: it is not deleted.
fn row_shows(row: &Row) -> bool {
    row.tracked().is_none_or(|w| w.kind() != WrapperKind::Deleted)
}

/// Whether `cell` shows in its row: it is not deleted, nor merged into the one above it.
fn cell_shows(cell: &Cell) -> bool {
    cell.props.vmerge != VMerge::Continue && cell.tracked().is_none_or(|w| w.element() != "w:cellDel")
}

/// The objects in `blocks`, in order.
pub(super) fn objects(blocks: &[Arc<Block>]) -> impl Iterator<Item = Placed<'_>> {
    let mut open: Vec<_> = blocks.iter().rev().map(|block| (block, true)).collect();
    let paragraphs = std::iter::from_fn(move || {
        loop {
            let (block, in_view) = open.pop()?;
            match &**block {
                Block::Para(p) => return Some((p, in_view)),
                Block::Table(t) => {
                    let cells = t.rows.iter().rev().flat_map(|row| row.cells.iter().rev().map(move |cell| (cell, row_shows(row))));
                    open.extend(cells.flat_map(|(cell, shows)| {
                        let in_view = in_view && shows && cell_shows(cell);
                        cell.blocks.iter().rev().map(move |block| (block, in_view))
                    }));
                }
            }
        }
    });
    paragraphs.zip(1..).flat_map(|((p, in_view), paragraph)| {
        p.object_offsets().into_iter().zip(&p.objects).map(move |(off, object)| Placed { object, p, off, paragraph, in_view })
    })
}

/// The text boxes that `blocks` show, those in other boxes too, and the notes to these and to `blocks`.
pub(super) fn shown_with(doc: &Document, blocks: &[Arc<Block>]) -> (BTreeSet<u32>, BTreeSet<u32>) {
    let (mut boxes, mut notes) = (BTreeSet::new(), BTreeSet::new());
    let mut open = vec![blocks];
    while let Some(blocks) = open.pop() {
        for at in objects(blocks) {
            let inside = at.object.text_boxes();
            match at.object {
                InlineObject::NoteRef { id, .. } if at.shows(doc) => _ = notes.insert(*id),
                _ if inside.is_empty() || !at.shows(doc) => {}
                _ => open.extend(inside.into_iter().filter(|id| boxes.insert(*id)).map(|id| blocks_of(doc, id))),
            }
        }
    }
    (boxes, notes)
}

/// Puts the values of recipient `row` in the place of the fields that show in `parts` of the letters `out`, which
/// [`check`] has passed. No rule goes with them: one in the text may have the same code as a field there that is no
/// recipient's.
pub(super) fn fill(s: &Session, out: &mut Document, parts: BTreeSet<u32>, row: usize) {
    for id in parts {
        for block in out.parts.get_mut(&id).into_iter().flat_map(|part| &mut part.blocks) {
            fill_block(s, &out.styles, Arc::make_mut(block), row);
        }
    }
}

fn fill_block(s: &Session, styles: &StyleSheet, block: &mut Block, row: usize) {
    match block {
        Block::Para(p) => {
            for off in p.object_offsets().into_iter().rev() {
                let Some(InlineObject::Field { instr, .. }) = p.object_at(off) else { continue };
                let Some(value) = mergefield_name(instr).filter(|_| text_shows(styles, p, off)).and_then(|_| eval(s, instr, row)) else { continue };
                let props = p.props_of_char(off).clone();
                let _ = p.delete(off, off + kition_doc_doc::para::OBJ.len_utf8());
                let _ = p.insert_text(off, &value, &props);
            }
        }
        Block::Table(t) => {
            for cell in t.rows.iter_mut().filter(|row| row_shows(row)).flat_map(|row| &mut row.cells).filter(|cell| cell_shows(cell)) {
                cell.blocks.iter_mut().for_each(|block| fill_block(s, styles, Arc::make_mut(block), row));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values are added up before any is written: one of each recipient for a field in a note, and one for all of
    /// them for a field in a header. What is hidden is not counted.
    #[test]
    fn the_values_beside_the_text_have_a_limit() {
        let mut doc = Document::from_text("Letter");
        let hidden = CharProps { hidden: Some(true), ..Default::default() };
        let paragraph = |code: &str, props: &CharProps| {
            let mut p = Paragraph::default();
            let object = InlineObject::Field { instr: code.into(), result: "Ada".into(), locked: false, code_runs: vec![], code_fields: vec![] };
            p.insert_object(0, object, props).unwrap();
            Arc::new(Block::Para(p))
        };
        let plain = CharProps::default();
        let note = vec![paragraph("MERGEFIELD Bio", &plain), paragraph("MERGEFIELD Bio", &hidden), paragraph("MERGEFIELD Bio", &plain)];
        let header = vec![paragraph("MERGEFIELD City", &plain)];
        let id = doc.add_part(PartKind::Footnote, note);
        let note = InlineObject::NoteRef { kind: kition_doc_doc::para::NoteKind::Footnote, id, custom: String::new() };
        doc.insert_object(&kition_doc_doc::Pos::body(0, 0), note, &plain).unwrap();
        doc.last_section.headers.default = Some(doc.add_part(PartKind::Header, header));
        let mut s = Session::new(doc);
        s.merge.headers = vec!["Bio".into(), "City".into()];
        s.merge.rows = vec![vec!["x".repeat(10), "Oslo".into()], vec!["y".repeat(20), "Oslo".into()]];
        let within = |rows: &[usize], most: usize| Check { s: &s, rows, most, bytes: 0, judged: HashMap::new() }.all();
        for (rows, bytes) in [(&[0, 1][..], 2 * 30 + 4), (&[1], 2 * 20 + 4)] {
            assert!(within(rows, bytes).is_ok(), "{rows:?}");
            let err = within(rows, bytes - 1).unwrap_err().to_string();
            assert!(err.contains("the values take more than"), "{err}");
        }
    }
}
