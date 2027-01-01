//! A mail merge fills the plainest fields beside the text of a letter, in its notes, headers and footers, and stops for
//! any other field of the recipient there: the document then stays as it was (`doc.mailings.merge`). The letters are
//! built here, and saved and opened again before and after.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::HashSet;
use std::io::{Read, Write};
use std::sync::Arc;

use kition_doc_doc::controls::W_NS;
use kition_doc_doc::drawing::{DrawingKind, rect};
use kition_doc_doc::para::{CodeField, NoteKind};
use kition_doc_doc::props::{CharProps, VMerge};
use kition_doc_doc::{
    Block, Comment, Document, InlineObject, Paragraph, PartKind, Path, Pos, Revision, RevisionKind, StoryRef, Table, Wrapper, para_block,
};
use kition_doc_engine::Session;
use serde_json::{Value, json};

/// A field whose code is `code` and that last showed `Ada`. Each `{name}` in `code` is a field of its own there,
/// which last showed `Ada` too.
fn field(code: &str) -> InlineObject {
    let (mut instr, mut code_fields, mut rest) = (String::new(), Vec::new(), code);
    while let Some((before, after)) = rest.split_once('{') {
        let (inner, after) = after.split_once('}').unwrap();
        instr.push_str(before);
        code_fields.push(CodeField { start: instr.len(), len: 3, instr: inner.trim().into() });
        instr.push_str("Ada");
        rest = after;
    }
    instr.push_str(rest);
    InlineObject::Field { instr, result: "Ada".into(), locked: false, code_runs: vec![], code_fields }
}

/// A field whose code is `code` and that last showed `shown`.
fn showing(code: &str, shown: &str) -> InlineObject {
    let mut object = field(code);
    if let InlineObject::Field { result, .. } = &mut object {
        *result = shown.into();
    }
    object
}

/// The field `object`, locked.
fn locked(mut object: InlineObject) -> InlineObject {
    if let InlineObject::Field { locked, .. } = &mut object {
        *locked = true;
    }
    object
}

/// `Dear ` and the field `object`.
fn dear(object: &InlineObject) -> Arc<Block> {
    let mut p = Paragraph::with_text("Dear ", Default::default());
    p.insert_object(p.len(), object.clone(), &Default::default()).unwrap();
    para_block(p)
}

fn text_box(doc: &mut Document, blocks: Vec<Arc<Block>>) -> InlineObject {
    let id = doc.add_part(PartKind::TextBox, blocks);
    let mut shape = InlineObject::new_shape(DrawingKind::TextBox, rect(), 90.0, 40.0);
    if let InlineObject::Shape { story, .. } = &mut shape {
        *story = Some(id);
    }
    shape
}

fn table(blocks: Vec<Arc<Block>>) -> Arc<Block> {
    let mut t = Table::new(1, 1, 200.0);
    t.rows[0].cells[0].blocks = blocks;
    Arc::new(Block::Table(t))
}

fn alone(object: InlineObject) -> Arc<Block> {
    only(object, &Default::default())
}

/// A paragraph with nothing but `object`, which has the formatting `props`.
fn only(object: InlineObject, props: &CharProps) -> Arc<Block> {
    let mut p = Paragraph::default();
    p.insert_object(0, object, props).unwrap();
    para_block(p)
}

/// A reference to a new footnote of `blocks`.
fn note_of(doc: &mut Document, blocks: Vec<Arc<Block>>) -> InlineObject {
    InlineObject::NoteRef { kind: NoteKind::Footnote, id: doc.add_part(PartKind::Footnote, blocks), custom: String::new() }
}

/// A formatting that leaves text out of the pages: hidden, and deleted by the first change of a document.
fn unseen() -> [CharProps; 2] {
    [CharProps { hidden: Some(true), ..Default::default() }, CharProps { del: Some(0), ..Default::default() }]
}

const TEXT: [&str; 6] = ["the text", "a table", "a table in a table", "a text box", "a text box in a text box", "a table in a text box"];
const NOTES: [&str; 3] = ["a footnote", "an endnote", "a table in a footnote"];
const MARGINS: [&str; 3] = ["the header", "the footer", "a table in a header"];

/// Where a merge fills no field.
const UNFILLED: [&str; 6] =
    ["a comment", "a reply to a comment", "a text box in a comment", "a text box in a footnote", "a text box in a header", "a text box in a footer"];

const PLAIN: &str =
    r"there a merge fills only a MERGEFIELD on its own, without a lock or a switch but \* MERGEFORMAT, that shows text in one paragraph";

/// Puts `Dear ` and the field `object` in `place` of the letter `doc`, whose first paragraph is `Letter`.
fn put(doc: &mut Document, place: &str, object: &InlineObject) {
    let at = &Pos::body(0, 0);
    let dear = dear(object);
    let blocks = match place.split_once(" in a ") {
        Some(("a text box", _)) => vec![alone(text_box(doc, vec![dear]))],
        Some(("a table", _)) => vec![table(vec![dear]), para_block(Paragraph::default())],
        _ => vec![dear],
    };
    match place.rsplit(" in a ").next().unwrap() {
        "the text" => doc.body.insert(1, blocks[0].clone()),
        "a table" | "table" => doc.body.insert(1, table(blocks)),
        "a text box" | "text box" => {
            let object = text_box(doc, blocks);
            doc.insert_object(at, object, &Default::default()).unwrap();
        }
        kind @ ("a footnote" | "footnote" | "an endnote") => {
            let (part, kind) = if kind == "an endnote" { (PartKind::Endnote, NoteKind::Endnote) } else { (PartKind::Footnote, NoteKind::Footnote) };
            let id = doc.add_part(part, blocks);
            doc.insert_object(at, InlineObject::NoteRef { kind, id, custom: String::new() }, &Default::default()).unwrap();
        }
        kind @ ("a comment" | "comment" | "a reply to a comment") => {
            let id = doc.comments.len() as u32 + 1;
            let part = doc.add_part(PartKind::Comment, blocks);
            let mut parent = None;
            if kind == "a reply to a comment" {
                let question = doc.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text("Question", Default::default()))]);
                doc.comments.insert(id + 1, Comment { part: question, author: "Ann".into(), ..Default::default() });
                parent = Some(id + 1);
            }
            doc.comments.insert(id, Comment { part, parent, author: "Ann".into(), ..Default::default() });
            let id = parent.unwrap_or(id);
            doc.insert_object(at, InlineObject::CommentEnd { id }, &Default::default()).unwrap();
            doc.insert_object(at, InlineObject::CommentStart { id }, &Default::default()).unwrap();
        }
        kind => {
            let part = doc.add_part(if kind.contains("header") { PartKind::Header } else { PartKind::Footer }, blocks);
            let set = if kind.contains("header") { &mut doc.last_section.headers } else { &mut doc.last_section.footers };
            match kind {
                kind if kind.contains("first-page") => set.first = Some(part),
                kind if kind.contains("even-page") => set.even = Some(part),
                _ => set.default = Some(part),
            }
        }
    }
}

fn letter(places: &[&str], code: &str) -> Document {
    letter_with(places, &field(code))
}

/// A letter with `object` in each of `places`.
fn letter_with(places: &[&str], object: &InlineObject) -> Document {
    let mut doc = Document::from_text("Letter\nEnd");
    for place in places {
        put(&mut doc, place, object);
    }
    doc
}

/// A paragraph of `line`, where what is between `<` and `>` is the code of a field.
fn paragraph(line: &str) -> Paragraph {
    let (mut p, mut rest) = (Paragraph::default(), line);
    while let Some((text, after)) = rest.split_once('<') {
        let (code, after) = after.split_once('>').unwrap();
        p.insert_text(p.len(), text, &Default::default()).unwrap();
        p.insert_object(p.len(), field(code), &Default::default()).unwrap();
        rest = after;
    }
    p.insert_text(p.len(), rest, &Default::default()).unwrap();
    p
}

/// A letter whose second paragraph is `line` ([`paragraph`]).
fn letter_of(line: &str) -> Document {
    let mut doc = Document::from_text("Letter\nEnd");
    doc.body.insert(1, para_block(paragraph(line)));
    doc
}

/// `doc` as it is once it is saved and opened, with `people` to send it to.
fn session(doc: &Document, people: &str) -> Session {
    opened(&kition_doc_docx::write(doc).unwrap(), people)
}

fn opened(file: &[u8], people: &str) -> Session {
    unsaved(kition_doc_docx::read(file).unwrap(), people)
}

/// `doc` as it was built, with `people` to send it to.
fn unsaved(doc: Document, people: &str) -> Session {
    let mut s = Session::new(doc);
    s.run("mailMerge.recipients", &json!({ "csv": people })).unwrap();
    s
}

/// Merges the letter of `s`, looks for `Ada` in every part of the file that is made of it, and opens that file.
fn merged(s: &mut Session, params: &Value) -> Document {
    s.run("mailMerge.finish", params).unwrap();
    let file = kition_doc_docx::write(&s.doc).unwrap();
    assert_eq!(parts_with(&file, "Ada"), Vec::<String>::new());
    kition_doc_docx::read(&file).unwrap()
}

/// The names of the parts of `file` that hold `text`.
fn parts_with(file: &[u8], text: &str) -> Vec<String> {
    let mut package = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
    let mut found = Vec::new();
    for i in 0..package.len() {
        let mut part = package.by_index(i).unwrap();
        let mut bytes = Vec::new();
        part.read_to_end(&mut bytes).unwrap();
        found.extend(bytes.windows(text.len()).any(|w| w == text.as_bytes()).then(|| part.name().to_owned()));
    }
    found
}

/// The paragraphs that begin with `Dear` in `blocks` and in every story that they lead to.
fn greetings(doc: &Document, blocks: &[Arc<Block>]) -> Vec<String> {
    fn go(doc: &Document, blocks: &[Arc<Block>], seen: &mut HashSet<u32>, out: &mut Vec<String>) {
        for block in blocks {
            match &**block {
                Block::Table(t) => t.rows.iter().flat_map(|row| &row.cells).for_each(|cell| go(doc, &cell.blocks, seen, out)),
                Block::Para(p) => {
                    out.extend(Some(p.plain_text().trim().to_owned()).filter(|text| text.starts_with("Dear")));
                    for o in &p.objects {
                        let mut parts = o.text_boxes();
                        match o {
                            InlineObject::NoteRef { id, .. } => parts.push(*id),
                            InlineObject::CommentStart { id } => {
                                parts.extend(doc.comments.iter().filter(|(other, c)| *other == id || c.parent == Some(*id)).map(|(_, c)| c.part));
                            }
                            _ => {}
                        }
                        for part in parts {
                            if seen.insert(part) {
                                go(doc, &doc.parts[&part].blocks, seen, out);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    go(doc, blocks, &mut HashSet::new(), &mut out);
    out
}

/// The greetings of each letter in `doc`.
fn letters(doc: &Document) -> Vec<Vec<String>> {
    let begins = |block: &Arc<Block>| block.as_para().is_some_and(|p| p.plain_text().trim().ends_with("Letter"));
    let starts: Vec<usize> = (0..doc.body.len()).filter(|i| begins(&doc.body[*i])).collect();
    let ends = starts.iter().skip(1).copied().chain([doc.body.len()]);
    starts.iter().zip(ends).map(|(start, end)| greetings(doc, &doc.body[*start..end])).collect()
}

/// What the headers and footers of `doc` say.
fn margins(doc: &Document) -> Vec<String> {
    let of = |part: &&kition_doc_doc::Part| matches!(part.kind, PartKind::Header | PartKind::Footer);
    doc.parts.values().filter(of).flat_map(|part| greetings(doc, &part.blocks)).collect()
}

/// The merge changes nothing and says `what`. The check says the same.
fn refused(s: &mut Session, what: &str) {
    let held = |s: &Session| (s.doc.clone(), s.path.clone(), s.password.clone(), s.dirty, s.undo_depth());
    let before = held(s);
    for params in [json!({}), json!({"path": "never-merged-here.docx"})] {
        let err = s.run("mailMerge.finish", &params).unwrap_err().to_string();
        assert!(err.contains(what), "{what}: {err}");
        assert_eq!(held(s), before, "{what}");
        let check = s.run("mailMerge.checkErrors", &json!({})).unwrap();
        assert_eq!((&check["ok"], &check["reason"]), (&json!(false), &json!(err)), "{what}");
    }
    assert!(!std::path::Path::new("never-merged-here.docx").exists());
}

/// The letters to `people` say `expected`.
fn says(doc: Document, people: &str, expected: &[&str]) {
    let mut s = unsaved(doc, people);
    assert_eq!(s.run("mailMerge.checkErrors", &json!({})).unwrap()["ok"], true);
    s.run("mailMerge.finish", &json!({})).unwrap();
    assert_eq!([margins(&s.doc), letters(&s.doc).concat()].concat(), expected);
}

#[test]
fn every_letter_shows_its_own_recipient_in_its_notes() {
    let places = [&TEXT[..], &NOTES].concat();
    for code in ["MERGEFIELD Name", " mergefield  \"Name\" "] {
        // A rule leaves the first and the third of the list out.
        let mut doc = letter(&places, code);
        doc.insert_object(&Pos::body(0, 0), field("SKIPIF {MERGEFIELD City} = \"\""), &Default::default()).unwrap();
        let mut s = session(&doc, "Name,City\nAl,\nBo,Oslo\nDi,\nCy,Rome");
        assert_eq!(s.run("mailMerge.checkErrors", &json!({})).unwrap(), json!({"ok": true, "unknownFields": [], "records": 4}));
        assert_eq!(letters(&merged(&mut s, &json!({}))), ["Bo", "Cy"].map(|name| vec![format!("Dear {name}"); places.len()]));
    }
}

/// The letters share their headers and footers: a field there is filled when it is the same for all of them.
#[test]
fn a_header_is_filled_for_everyone_or_stops_the_merge() {
    for place in [&MARGINS[..], &["the first-page header", "the first-page footer", "the even-page header", "the even-page footer"]].concat() {
        let letter = |code: &str| {
            let mut doc = letter(&["the text", place], code);
            doc.last_section.title_page = true;
            doc.settings.even_odd_headers = true;
            doc
        };
        // One recipient, or one that a rule leaves.
        let mut s = session(&letter("MERGEFIELD Name"), "Name\nBo\nCy");
        let out = merged(&mut s, &json!({"to": 1}));
        assert_eq!((margins(&out), letters(&out)), (vec!["Dear Bo".into()], vec![vec!["Dear Bo".into()]]), "{place}");
        let mut doc = letter("MERGEFIELD Name");
        doc.insert_object(&Pos::body(0, 0), field("SKIPIF {MERGEFIELD Name} = \"Bo\""), &Default::default()).unwrap();
        let mut s = session(&doc, "Name\nBo\nCy");
        assert_eq!(s.run("mailMerge.checkErrors", &json!({})).unwrap()["ok"], true);
        assert_eq!(margins(&merged(&mut s, &json!({}))), ["Dear Cy"], "{place}");
        // The same value for all, and another one for each.
        let mut s = session(&letter("MERGEFIELD City"), "Name,City\nBo,Oslo\nCy,Oslo");
        let out = merged(&mut s, &json!({}));
        assert_eq!((margins(&out), letters(&out).len()), (vec!["Dear Oslo".into()], 2), "{place}");
        let named = if place.contains("header") { "a header" } else { "a footer" };
        let differ = "the letters share their headers and footers, and the recipients do not all have the same value";
        let mut s = session(&letter("MERGEFIELD Name"), "Name\nBo\nCy");
        refused(&mut s, &format!("the field MERGEFIELD Name in {named}, paragraph 1: {differ}"));
    }
}

/// A header that no page shows stays as it is. No value of the list is written there, where nobody would see it.
#[test]
fn a_header_that_no_page_shows_stays() {
    for place in ["the first-page header", "the even-page footer", "a text box in a first-page header"] {
        for object in
            [showing("MERGEFIELD Note", ""), showing("MERGEFIELD Ghost", "Ghost"), showing("MERGEFIELD Note \\* Upper", "NOTE"), field("PAGE")]
        {
            let mut doc = letter(&["the text"], "MERGEFIELD Name");
            put(&mut doc, place, &object);
            let mut s = session(&doc, "Name,Note\nBo,owes 500");
            let kept = |doc: &Document| doc.parts.values().map(|part| part.blocks.clone()).collect::<Vec<_>>();
            let before = kept(&s.doc);
            assert_eq!(s.run("mailMerge.checkErrors", &json!({})).unwrap()["ok"], true, "{place}");
            s.run("mailMerge.finish", &json!({})).unwrap();
            assert_eq!((kept(&s.doc), letters(&s.doc)), (before, vec![vec!["Dear Bo".into()]]), "{place}");
        }
    }
}

/// What is deleted or hidden, and what only that leads to, stays as it is and does not stop the merge. No value of the
/// list is written where no page shows it.
#[test]
fn what_is_deleted_or_hidden_stays() {
    type Put<'a> = &'a dyn Fn(&mut Document, InlineObject);
    let at = &Pos::body(0, 0);
    let in_note = |doc: &mut Document, block: Arc<Block>| {
        let note = note_of(doc, vec![block, para_block(Paragraph::default())]);
        doc.insert_object(at, note, &Default::default()).unwrap();
    };
    // A table in a note, whose second row has the field.
    let in_row = |doc: &mut Document, field: InlineObject, change: &dyn Fn(&mut Table)| {
        let mut t = Table::new(2, 1, 200.0);
        t.rows[1].cells[0].blocks = vec![alone(field)];
        change(&mut t);
        in_note(doc, Arc::new(Block::Table(t)));
    };
    for props in unseen() {
        let ways: [(&str, Put); 10] = [
            ("the place of its note", &|doc, field| {
                let note = note_of(doc, vec![alone(field)]);
                doc.insert_object(at, note, &props).unwrap();
            }),
            ("the text box with its note", &|doc, field| {
                let note = note_of(doc, vec![alone(field)]);
                let shape = text_box(doc, vec![alone(note)]);
                doc.insert_object(at, shape, &props).unwrap();
            }),
            ("the field in a note", &|doc, field| in_note(doc, only(field, &props))),
            ("the field in a header", &|doc, field| {
                doc.last_section.headers.default = Some(doc.add_part(PartKind::Header, vec![only(field, &props)]));
            }),
            ("the text box in a footer", &|doc, field| {
                let shape = text_box(doc, vec![alone(field)]);
                doc.last_section.footers.default = Some(doc.add_part(PartKind::Footer, vec![only(shape, &props)]));
            }),
            ("the place of its note in a header", &|doc, field| {
                let note = note_of(doc, vec![alone(field)]);
                doc.last_section.headers.default = Some(doc.add_part(PartKind::Header, vec![only(note, &props)]));
            }),
            ("the field in a comment", &|doc, field| {
                put(doc, "a comment", &field);
                let comment = doc.comments[&1].part;
                doc.parts.get_mut(&comment).unwrap().blocks = vec![only(field, &props)];
            }),
            ("its row", &|doc, field| in_row(doc, field, &|t| t.rows[1].wrap.push(Wrapper::revision(1, false, "Ann", "")))),
            ("its cell", &|doc, field| {
                in_row(doc, field, &|t| {
                    let Block::Para(p) = Arc::make_mut(&mut t.rows[1].cells[0].blocks[0]) else { panic!() };
                    p.wrap.push(Wrapper::kept(1, format!(r#"<w:cellDel xmlns:w="{W_NS}" w:author="Ann"/>"#)));
                });
            }),
            ("a cell that is part of the one above", &|doc, field| {
                in_row(doc, field, &|t| {
                    t.rows[0].cells[0].props.vmerge = VMerge::Restart;
                    t.rows[1].cells[0].props.vmerge = VMerge::Continue;
                });
            }),
        ];
        for (what, put_there) in ways {
            for code in ["MERGEFIELD Debt", "MERGEFIELD Ghost", r"MERGEFIELD Debt \* Upper", "GREETINGLINE"] {
                let mut doc = letter(&["the text", "a footnote"], "MERGEFIELD Name");
                doc.revisions.push(Revision { kind: RevisionKind::Delete, author: "Ann".into(), date: String::new() });
                put_there(&mut doc, showing(code, "before"));
                let people = "Name,Debt\nBo,owes 500\nCy,owes 700";
                for mut s in [unsaved(doc.clone(), people), session(&doc, people)] {
                    assert_eq!(s.run("mailMerge.checkErrors", &json!({})).unwrap()["ok"], true, "{what}: {code}");
                    let out = merged(&mut s, &json!({}));
                    assert_eq!(letters(&out), [["Dear Bo", "Dear Bo"], ["Dear Cy", "Dear Cy"]], "{what}: {code}");
                    let stays =
                        |o: &InlineObject| matches!(o, InlineObject::Field { instr, result, .. } if instr.trim() == code && result == "before");
                    assert!(out.any_object(stays), "{what}: {code}");
                    assert_eq!(parts_with(&kition_doc_docx::write(&s.doc).unwrap(), "owes"), Vec::<String>::new(), "{what}: {code}");
                }
            }
        }
    }
}

/// Whose a note is that a header, a comment or another note refers to cannot be told: a field of the recipient in it stops
/// the merge, also when the text refers to it as well. Notes may refer to each other.
#[test]
fn a_note_to_what_is_beside_the_text_stops_the_merge() {
    for place in [&NOTES[..], &MARGINS, &UNFILLED].concat() {
        for (code, in_text) in [("MERGEFIELD Name", false), ("MERGEFIELD Name", true), ("PAGE", true)] {
            let mut doc = letter(&["the text"], "MERGEFIELD Name");
            let note = note_of(&mut doc, vec![dear(&field(code))]);
            let between = note_of(&mut doc, vec![alone(note.clone())]);
            for of in [&note, &between] {
                let InlineObject::NoteRef { id, .. } = of else { panic!() };
                doc.parts.get_mut(id).unwrap().blocks.push(alone(between.clone()));
            }
            put(&mut doc, place, &between);
            if in_text {
                doc.insert_object(&Pos::body(0, 0), note, &Default::default()).unwrap();
            }
            let mut s = unsaved(doc, "Name\nBo\nBo");
            if code == "PAGE" {
                assert_eq!(s.run("mailMerge.checkErrors", &json!({})).unwrap()["ok"], true, "{place}");
                continue;
            }
            refused(&mut s, "the field MERGEFIELD Name in a note in ");
            refused(&mut s, ", paragraph 1: a merge fills no field there");
            let kinds = ["a footnote", "an endnote", "a header", "a footer", "a comment"];
            let kind = kinds.into_iter().find(|kind| kind.split_once(' ').is_some_and(|(_, kind)| place.ends_with(kind))).unwrap();
            if !in_text {
                refused(&mut s, &format!(" in a note in {kind}, "));
            }
        }
    }
}

/// The values for the fields beside the text are measured before any is written.
#[test]
fn too_much_for_the_notes_stops_the_merge() {
    let mut doc = letter(&["the text"], "MERGEFIELD Name");
    let note = note_of(&mut doc, vec![dear(&field("MERGEFIELD Bio")); 65]);
    doc.insert_object(&Pos::body(0, 0), note, &Default::default()).unwrap();
    let mut s = unsaved(doc, "Name,Bio\nBo,-\nCy,-");
    s.merge.rows = vec![vec!["Bo".into(), "x".repeat(2 << 20)]; 2];
    refused(&mut s, "the values take more than 256 MiB");
}

/// Every letter has the headers and footers of a section that ends in the letter of its own: these are filled as well.
#[test]
fn the_headers_of_every_section_are_filled_in_every_letter() {
    for footer in [false, true] {
        let mut doc = letter(&["the text"], "MERGEFIELD Name");
        let mut first = doc.last_section.clone();
        let part = doc.add_part(if footer { PartKind::Footer } else { PartKind::Header }, vec![dear(&field("MERGEFIELD Name"))]);
        if footer {
            first.footers.default = Some(part)
        } else {
            first.headers.default = Some(part)
        }
        let Block::Para(p) = Arc::make_mut(&mut doc.body[1]) else { panic!() };
        p.section = Some(Box::new(first));
        let out = merged(&mut session(&doc, "Name\nBo\nBo"), &json!({}));
        let sections = out.sections();
        let shown = sections.iter().filter_map(|(_, section)| if footer { section.footers.default } else { section.headers.default });
        let shown: Vec<Vec<String>> = shown.map(|id| greetings(&out, &out.parts[&id].blocks)).collect();
        assert!(shown.len() >= 2 && shown.iter().all(|greeting| greeting == &["Dear Bo"]), "{shown:?}");
        assert_eq!(letters(&out), [["Dear Bo"], ["Dear Bo"]]);
        refused(&mut session(&doc, "Name\nBo\nCy"), "the letters share their headers and footers");
    }
}

/// Beside the text a merge fills a MERGEFIELD on its own. Any other field of the recipient there stops it, whatever the
/// list has for that and whatever the field last showed. One that is not of the recipient stays.
#[test]
fn any_other_field_beside_the_text_stops_the_merge() {
    let kept = std::env::temp_dir().join(format!("kition-doc-beside-{}.docx", std::process::id()));
    std::fs::write(&kept, "kept").unwrap();
    for place in [&NOTES[..], &MARGINS, &UNFILLED].concat() {
        let why = if UNFILLED.contains(&place) { "a merge fills no field there" } else { PLAIN };
        for (code, named) in [
            ("MERGEFIELD Name \\* Upper", "the field MERGEFIELD Name in "),
            ("MERGEFIELD {QUOTE Name}", "the field MERGEFIELD in "),
            ("ADDRESSBLOCK \\f \"<<_FIRST0_>>\"", "the field ADDRESSBLOCK in "),
            ("GREETINGLINE", "the field GREETINGLINE in "),
            ("MERGEREC", "the field MERGEREC in "),
            ("NEXT", "the field NEXT in "),
            ("SKIPIF {MERGEFIELD Name} = \"x\"", "the field SKIPIF in "),
            ("IF {MERGEFIELD Name} = \"Bo\" \"Bo\" \"\"", "a field with MERGEFIELD in its code in "),
            ("IF \"1\" = \"1\" \"{GREETINGLINE}\" \"\"", "a field with GREETINGLINE in its code in "),
            ("QUOTE \"{MERGEFIELD Name}\"", "a field with MERGEFIELD in its code in "),
            ("HYPERLINK \"mailto:{MERGEFIELD Name}\"", "a field with MERGEFIELD in its code in "),
        ] {
            for people in ["Name\nBo", "FIRST NAME,First Name,Name\nAda,Bo,Bo"] {
                let mut s = session(&letter_with(&[place], &showing(code, "Bo")), people);
                refused(&mut s, named);
                refused(&mut s, &format!(", paragraph 1: {why}"));
            }
        }
        // The condition as `mailMerge.rules` writes it.
        let mut written = field("");
        let InlineObject::Field { instr, .. } = &mut written else { panic!() };
        *instr = "IF { MERGEFIELD Name } = \"Bo\" \"here\" \"abroad\"".into();
        for object in [written, showing("MERGEFIELD Name", ""), locked(showing("MERGEFIELD Name", "Bo"))] {
            let mut s = session(&letter_with(&[place], &object), "Name\nBo");
            refused(&mut s, why);
            s.run("mailMerge.finish", &json!({"path": kept.to_str().unwrap()})).unwrap_err();
            assert_eq!(std::fs::read(&kept).unwrap(), b"kept", "{place}");
        }
        for code in ["DOCPROPERTY Title", "NEXT_YEAR", "QUOTE \"{PAGE}\"", "IF \"1\" = \"1\" \"no\" \"\""] {
            says(letter(&[place], code), "Name\nBo", &["Dear Ada"]);
        }
        // Braces that are only text.
        let mut quoted = field("");
        let InlineObject::Field { instr, .. } = &mut quoted else { panic!() };
        *instr = "QUOTE \"{ MERGEFIELD Name }\"".into();
        says(letter_with(&[place], &quoted), "Name\nBo", &["Dear Ada"]);
    }
    std::fs::remove_file(&kept).unwrap();
    // The plain field, where a merge fills none.
    for place in UNFILLED {
        refused(&mut session(&letter(&[place], "MERGEFIELD Name"), "Name\nAda"), "a merge fills no field there");
    }
    // One in what another field shows.
    let mut p = Paragraph::with_text("Dear ", Default::default());
    let link = InlineObject::FieldStart { instr: "HYPERLINK \"https://example.org\"".into(), locked: false };
    for object in [link, field("MERGEFIELD Name"), InlineObject::FieldEnd] {
        p.insert_object(p.len(), object, &Default::default()).unwrap();
    }
    let mut doc = letter(&["a footnote"], "PAGE");
    doc.parts.values_mut().for_each(|part| part.blocks = vec![para_block(p.clone())]);
    refused(&mut session(&doc, "Name\nBo"), PLAIN);
}

/// The switch that keeps the look of a field leaves its text as it is. No other switch goes with it.
#[test]
fn a_field_that_keeps_its_look_is_filled_beside_the_text() {
    for place in ["a footnote", "an endnote", "the header", "the footer"] {
        for switches in [r"\* MERGEFORMAT", r"\*mergeformat", r"\* MergeFormat  \* MERGEFORMAT"] {
            let mut s = session(&letter(&[place], &format!("MERGEFIELD Name {switches}")), "Name\nBo");
            assert_eq!(s.run("mailMerge.checkErrors", &json!({})).unwrap()["ok"], true, "{place} {switches}");
            let out = merged(&mut s, &json!({}));
            assert_eq!([margins(&out), letters(&out).concat()].concat(), ["Dear Bo"], "{place} {switches}");
        }
        for switches in [r"\* MERGEFORMAT \* Upper", r#"\b "Dr. " \* MERGEFORMAT"#, r"\* CHARFORMAT", r"\* MERGEFORMATS", r"\*", "MERGEFORMAT"] {
            refused(&mut session(&letter(&[place], &format!("MERGEFIELD Name {switches}")), "Name\nBo"), PLAIN);
        }
    }
}

/// A rule in the text and a field with the same code beside it: the one there is no recipient's, and stays.
#[test]
fn a_field_that_is_no_recipients_stays_beside_a_rule() {
    let code = "IF \"1\" = \"1\" \"yes\" \"\"";
    says(letter(&["the text", "a footnote", "the header"], code), "Name\nBo", &["Dear Ada", "Dear Ada", "Dear yes"]);
}

/// The recipients need the column that a field beside the text names, and one value for it.
#[test]
fn a_field_beside_the_text_needs_its_column() {
    let several = "the recipients have more than one column of that name, with different values";
    for place in ["a footnote", "the header"] {
        let name = letter(&[place], "MERGEFIELD Name");
        refused(&mut session(&letter(&[place], "MERGEFIELD Ghost"), "Name\nBo"), "the recipients have no such column");
        for people in ["NAME,Name\nAda,Bo", "Name,NAME\nBo,Ada", "Name,Name\nAda,Bo"] {
            refused(&mut session(&name, people), several);
        }
        says(name, "NAME,Name\nBo,Bo", &["Dear Bo"]);
    }
}

/// What a message says of a field is its name and its place. Nothing else of the document is in it, which may be hidden.
#[test]
fn a_message_says_nothing_of_what_is_hidden() {
    for (code, named) in [
        ("MERGEFIELD Name \\b \"salary 50000\"", "the field MERGEFIELD Name"),
        ("IF \"1\" = \"1\" \"{QUOTE \"salary 50000\"}\" \"{NEXT}\"", "a field with NEXT in its code"),
        ("salary50000 {MERGEFIELD Name}", "a field with MERGEFIELD in its code"),
    ] {
        let mut doc = letter(&["a footnote"], code);
        let story = StoryRef::Part(*doc.parts.keys().next().unwrap());
        doc.insert_text(&Pos::new(story, Path::top(0), 0), "salary 50000 ", &Default::default()).unwrap();
        let mut s = unsaved(doc, "Name\nBo");
        refused(&mut s, named);
        let said = s.run("mailMerge.finish", &json!({})).unwrap_err().to_string();
        assert_eq!(said, format!("mail merge cannot fill {named} in a footnote, paragraph 1: {PLAIN}"));
    }
    // Of the text the check says what it did: the columns that are missing.
    let doc = letter(&["the text"], "IF \"1\" = \"1\" \"{QUOTE \"salary 50000\"}\" \"\"");
    let check = unsaved(doc, "Name\nBo").run("mailMerge.checkErrors", &json!({})).unwrap();
    assert_eq!(check, json!({"ok": true, "unknownFields": [], "records": 1}));
}

/// What was said about a field stays in the letters, with its replies, where the value for a recipient is empty.
#[test]
fn a_comment_on_an_empty_value_stays() {
    for place in ["the text", "a footnote"] {
        let mut doc = letter(&[place], "MERGEFIELD City");
        let story = doc.parts.keys().next().map_or(StoryRef::Body, |id| StoryRef::Part(*id));
        let path = Path::top(usize::from(story == StoryRef::Body));
        for (id, parent) in [(1, None), (2, Some(1))] {
            let part = doc.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text("Really?", Default::default()))]);
            doc.comments.insert(id, Comment { part, parent, author: "Ann".into(), ..Default::default() });
        }
        for (off, object) in [(8, InlineObject::CommentEnd { id: 1 }), (5, InlineObject::CommentStart { id: 1 })] {
            doc.insert_object(&Pos::new(story, path.clone(), off), object, &Default::default()).unwrap();
        }
        let mut s = session(&doc, "Name,City\nBo,\nCy,Rome");
        s.run("mailMerge.finish", &json!({})).unwrap();
        assert_eq!(letters(&s.doc), [["Dear"], ["Dear Rome"]], "{place}");
        let reopened = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
        for doc in [&s.doc, &reopened] {
            assert_eq!(doc.comments.len(), 4, "{place}");
            assert!(
                doc.comments
                    .keys()
                    .filter(|id| doc.comments[id].parent.is_none())
                    .all(|id| doc.any_object(|o| *o == InlineObject::CommentStart { id: *id }))
            );
        }
    }
}

fn run(xml: &str) -> String {
    format!("<w:r>{xml}</w:r>")
}

/// The runs of a field with the code `code`, runs of a file, that shows `shown`, which are runs too.
fn field_xml(code: &str, shown: &str) -> String {
    let mark = |kind: &str| run(&format!(r#"<w:fldChar w:fldCharType="{kind}"/>"#));
    [&mark("begin"), code, &mark("separate"), shown, &mark("end")].concat()
}

fn code(text: &str) -> String {
    run(&format!(r#"<w:instrText xml:space="preserve">{text}</w:instrText>"#))
}

fn words(text: &str) -> String {
    run(&format!(r#"<w:t xml:space="preserve">{text}</w:t>"#))
}

/// A file with a letter whose footnote has the paragraphs `note`.
fn file(note: &str) -> Vec<u8> {
    let ns = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    let rels = |id: &str, target: &str| {
        let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{office}/{id}" Target="{target}"/></Relationships>"#
        )
    };
    let text = format!(
        r#"<w:document {ns}><w:body><w:p>{}{}</w:p><w:p/><w:sectPr/></w:body></w:document>"#,
        run(r#"<w:footnoteReference w:id="2"/>"#),
        words("Letter")
    );
    let note = format!(r#"<w:footnotes {ns}><w:footnote w:id="2">{note}</w:footnote></w:footnotes>"#);
    let mut package = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, xml) in [
        ("_rels/.rels", rels("officeDocument", "word/document.xml")),
        ("word/_rels/document.xml.rels", rels("footnotes", "footnotes.xml")),
        ("word/document.xml", text),
        ("word/footnotes.xml", note),
    ] {
        package.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        package.write_all(xml.as_bytes()).unwrap();
    }
    package.finish().unwrap().into_inner()
}

/// A field that runs over paragraphs shows nothing once it is read, and what it showed is text after it: the merge stops.
#[test]
fn a_field_over_paragraphs_in_a_note_stops_the_merge() {
    let [begin, separate, end] = ["begin", "separate", "end"].map(|kind| run(&format!(r#"<w:fldChar w:fldCharType="{kind}"/>"#)));
    let (name, next) = (code("MERGEFIELD Name"), "</w:p><w:p>");
    let inner = field_xml(&name, &words("Ada"));
    let empty = field_xml(&name, "");
    for (xml, named) in [
        // Its code in the first paragraph, and in the second what it shows.
        ([&*begin, &name, next, &separate, &words("Ada"), &end].concat(), "the field MERGEFIELD Name"),
        ([&*begin, &name, &separate, &words("Ada"), next, &words("Ada"), &end].concat(), "the field MERGEFIELD Name"),
        (
            [&*begin, &code("QUOTE \"to "), &inner, &code("\""), &separate, &words("to Ada"), next, &end].concat(),
            "a field with MERGEFIELD in its code",
        ),
        // The field in the code shows nothing.
        ([&*begin, &code("QUOTE "), &empty, &separate, &words("to Ada"), next, &end].concat(), "a field with MERGEFIELD in its code"),
    ] {
        let file = file(&format!("<w:p>{xml}</w:p>"));
        // As it is, and once it was saved.
        for file in [&file, &kition_doc_docx::write(&kition_doc_docx::read(&file).unwrap()).unwrap()] {
            refused(&mut opened(file, "Name\nBo"), &format!("{named} in a footnote, paragraph 1: {PLAIN}"));
        }
    }
    // One in the code of a field in the code.
    let deep = |innermost: &str| {
        let quote = field_xml(&[code("QUOTE "), field_xml(&code(innermost), &words("Ada"))].concat(), &words("Ada"));
        file(&format!("<w:p>{}{}</w:p>", words("Dear "), field_xml(&[code("QUOTE \""), quote, code("\"")].concat(), &words("Ada"))))
    };
    refused(&mut opened(&deep("MERGEFIELD Name"), "Name\nBo"), "a field with MERGEFIELD in its code in a footnote");
    let mut s = opened(&deep("PAGE"), "Name\nBo");
    s.run("mailMerge.finish", &json!({})).unwrap();
    assert_eq!(letters(&s.doc), [["Dear Ada"]]);
}

/// `mailMerge.rules` inserts the rules that it names, and refuses any other.
#[test]
fn a_rule_that_is_not_known_is_not_inserted() {
    let mut s = Session::new(Document::from_text("Letter"));
    for rule in ["NEXTIF", "nextif", "SET"] {
        let before = s.doc.clone();
        let err = s.run("mailMerge.rules", &json!({"rule": rule, "field": "Name", "value": "X"})).unwrap_err().to_string();
        assert!(err.contains("`rule` is IF, SKIPIF, NEXT or MERGEREC"), "{err}");
        assert_eq!((&s.doc, s.undo_depth()), (&before, 0), "{rule}");
    }
    for (rule, code) in [(" next ", "NEXT"), ("MERGEREC", "MERGEREC")] {
        s.run("mailMerge.rules", &json!({ "rule": rule })).unwrap();
        assert!(s.doc.any_object(|o| matches!(o, InlineObject::Field { instr, .. } if instr.trim() == code)), "{rule}");
    }
}

/// A letter has the values as the list gives them. The answer of the merge names up to three fields that ask for
/// another look, with the letters of their switches, and counts the others.
#[test]
fn the_answer_names_the_formats_that_the_letters_do_not_show() {
    let noted_to = |people: &str, doc: Document, params: Value| {
        let mut s = unsaved(doc, people);
        let mut answer = s.run("mailMerge.finish", &params).unwrap();
        let note = answer.as_object_mut().unwrap().remove("note").map(|note| note.as_str().unwrap().to_owned());
        assert_eq!(answer, json!({"records": if params == json!({}) { 2 } else { 1 }}));
        assert!(note.as_ref().is_none_or(|note| s.status == *note));
        (note, letters(&s.doc).concat())
    };
    let noted = |doc: Document, params: Value| noted_to("Name,Amount,Day\nBo,1.5,2026-01-02\nCy,,", doc, params).0;
    for line in [
        "<MERGEFIELD Name> <MERGEREC> <GREETINGLINE> <ADDRESSBLOCK>",
        r#"<MERGEFIELD Name \m \v \b "">"#,
        r"<GREETINGLINE \l 1033> <MERGEREC \* Arabic> <PAGE \* Roman>",
    ] {
        assert_eq!(noted(letter_of(line), json!({})), None, "{line}");
    }
    let note = |fields: &str| Some(format!("Some fields ask for a format that the letters do not show: {fields}. Check them in the letters."));
    let (amount, named) = (r##"MERGEFIELD Amount \# "0.00""##, r"MERGEFIELD Amount \#");
    let twice = format!("<{amount}> <MERGEFIELD Name> <{amount}>");
    assert_eq!(noted(letter_of(&twice), json!({})), note(named));
    // Nobody misses the format of a value that is not there.
    assert_eq!(noted(letter_of(&twice), json!({"from": 2})), None);
    // Nor that of one that is in it already.
    let amounts = |people: &str| noted_to(people, letter(&["the text"], amount), json!({}));
    assert_eq!(amounts("Amount\n1.50\n12.00"), (None, vec!["Dear 1.50".into(), "Dear 12.00".into()]));
    assert_eq!(amounts("Amount\n-1.50\n-0.25"), (None, vec!["Dear -1.50".into(), "Dear -0.25".into()]));
    assert_eq!(amounts("Amount\n1.50\n12"), (note(named), vec!["Dear 1.50".into(), "Dear 12".into()]));
    assert_eq!(amounts("Amount\n1.50\n-0.00").0, note(named));
    let upper = r"MERGEFIELD Name \* Upper";
    assert_eq!(noted_to("Name\nBo", letter(&["the text"], upper), json!({"to": 1})), (note(r"MERGEFIELD Name \*"), vec!["Dear Bo".into()]));
    assert_eq!(noted_to("Name\nBO", letter(&["the text"], upper), json!({"to": 1})), (None, vec!["Dear BO".into()]));
    let many = [upper, r#"MERGEFIELD Day \@ "d MMMM""#, r#"GREETINGLINE \f "Hello""#, r"MERGEREC \*Roman", amount];
    let named = r"MERGEFIELD Name \*, MERGEFIELD Day \@, GREETINGLINE \f";
    let line = |codes: &[&str]| codes.iter().map(|code| format!("<{code}>")).collect::<String>();
    assert_eq!(noted(letter_of(&line(&many)), json!({})), note(&format!("{named} and 2 more")));
    assert_eq!(noted(letter_of(&line(&many[..4])), json!({})), note(&format!("{named} and 1 more")));
    // The switch that keeps the look of a field asks for nothing.
    assert_eq!(noted(letter_of(r"<MERGEFIELD Name \* mergeformat \* MERGEFORMAT> <GREETINGLINE \* MERGEFORMAT>"), json!({})), None);
    let both = r##"<MERGEFIELD Amount \* MERGEFORMAT \# "0.00" \* MERGEFORMAT>"##;
    assert_eq!(noted(letter_of(both), json!({})), note(r"MERGEFIELD Amount \#"));
    // The one that asks for the look of the code is named.
    assert_eq!(noted(letter_of(r"<MERGEFIELD Name \* MERGEFORMAT \*charformat>"), json!({})), note(r"MERGEFIELD Name \*"));
    // Two that ask for the same switches of a column are named once, and no text of a code is.
    for (codes, named) in [
        (&[upper, r"MERGEFIELD Name \* Lower"][..], r"MERGEFIELD Name \*"),
        (&[r#"MERGEFIELD Name \b "salary 50000" \f "!""#], r"MERGEFIELD Name \b \f"),
        (&[r#"MERGEFIELD Name \b "\# 0 \" \* Upper""#], r"MERGEFIELD Name \b"),
    ] {
        assert_eq!(noted(letter_of(&line(codes)), json!({})), note(named));
    }
    // The names of an address are missed also where nothing else is in it.
    let address = r#"ADDRESSBLOCK \d \f "<<_FIRST0_>>" \l 1033"#;
    assert_eq!(noted(letter(&["the text"], address), json!({})), note(r"ADDRESSBLOCK \d \f"));
    // What the field in the code asks for cannot be told.
    let instr = r"MERGEFIELD Name \f \* Upper";
    let code_fields = vec![CodeField { start: instr.len() - 8, len: 8, instr: "REF Suffix".into() }];
    let object = InlineObject::Field { instr: instr.into(), result: "Ada".into(), locked: false, code_runs: vec![], code_fields };
    assert_eq!(noted(letter_with(&["the text"], &object), json!({})), note(r"MERGEFIELD \f"));
    // One in a text box is named. One that is hidden or deleted is not, nor is one in a text box that is.
    let mut doc = letter(&["the text"], "MERGEFIELD Name");
    doc.revisions.push(Default::default());
    assert_eq!(noted(letter(&["a text box"], upper), json!({})), note(r"MERGEFIELD Name \*"));
    for props in unseen() {
        for in_box in [false, true] {
            let mut doc = doc.clone();
            let object = if in_box { text_box(&mut doc, vec![alone(field(upper))]) } else { field(upper) };
            doc.insert_object(&Pos::body(0, 0), object, &props).unwrap();
            assert_eq!(noted(doc, json!({})), None, "{props:?} {in_box}");
        }
    }
}
