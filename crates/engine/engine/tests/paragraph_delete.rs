//! `paragraph.delete` takes the selected paragraphs away whole (`doc.text.typing/delete-paragraphs`):
//! none of them stays behind empty, those around them keep their own formatting, and what the
//! document needs (a paragraph in a cell, between two tables, the section break of the text before)
//! stays.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_doc::{Block, SectionProps, StoryRef};
use kition_doc_engine::Session;
use serde_json::json;

fn session(text: &str) -> Session {
    let mut s = Session::new(kition_doc_doc::Document::new());
    s.run("file.setText", &json!({ "text": text })).unwrap();
    s.doc.ensure_para_ids();
    s.run("caret.docStart", &json!({})).unwrap();
    s
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

fn delete(s: &mut Session, from: usize, to: usize) {
    let end = s.doc.body[to].as_para().unwrap().scalar_len();
    s.run("select.range", &json!({ "anchor": { "block": from, "off": 0 }, "focus": { "block": to, "off": end } })).unwrap();
    s.run("paragraph.delete", &json!({})).unwrap();
}

fn kinds(s: &Session) -> String {
    s.doc.body.iter().map(|b| if matches!(&**b, Block::Table(_)) { 'T' } else { 'p' }).collect()
}

fn table(s: &mut Session, block: usize) {
    s.run("caret.set", &json!({ "pos": { "block": block, "off": 0 } })).unwrap();
    s.run("table.insert", &json!({ "rows": 1, "columns": 2 })).unwrap();
}

#[test]
fn neighbours_go_and_the_next_paragraph_keeps_its_own_formatting() {
    let mut s = session("Title\n\n\n\nBody\nEnd");
    s.run("caret.set", &json!({ "pos": { "block": 4, "off": 0 } })).unwrap();
    s.run("paragraph.set", &json!({ "props": { "align": "center", "indentFirstLine": 32 } })).unwrap();
    let body = s.doc.body[4].as_para().unwrap().props.clone();
    delete(&mut s, 1, 3);
    assert_eq!(text(&s), "Title\nBody\nEnd");
    assert_eq!(s.doc.body[1].as_para().unwrap().props, body, "its id too");
    delete(&mut s, 1, 2);
    assert_eq!(text(&s), "Title");
    delete(&mut s, 0, 0);
    assert_eq!((text(&s).as_str(), kinds(&s).as_str()), ("", "p"), "a document has one paragraph");
    s.run("edit.undo", &json!({})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(text(&s), "Title\nBody\nEnd");
}

#[test]
fn a_paragraph_stays_where_tables_need_one() {
    let mut s = session("A\n\n\nB");
    table(&mut s, 2);
    table(&mut s, 1);
    let before = kinds(&s);
    let (first, last) = (before.find('T').unwrap(), before.rfind('T').unwrap());
    let between = last - first - 1;
    assert!(between > 0, "{before}");
    delete(&mut s, first + 1, last - 1);
    assert!(kinds(&s).contains("TpT"), "{} was {before}", kinds(&s));
    // After the last table: the text goes, one empty paragraph stays.
    let end = s.doc.body.len() - 1;
    let from = kinds(&s).rfind('T').unwrap() + 1;
    delete(&mut s, from, end);
    assert!(kinds(&s).ends_with("Tp") && !text(&s).contains('B'), "{}: {}", kinds(&s), text(&s));
    // The only paragraph of a cell is emptied.
    let table = kinds(&s).find('T').unwrap();
    s.run("caret.set", &json!({ "pos": { "story": "body", "path": [table, 0, 0, 0], "off": 0 } })).unwrap();
    s.run("text.insert", &json!({ "text": "cell" })).unwrap();
    s.run("paragraph.delete", &json!({})).unwrap();
    let Block::Table(t) = &*s.doc.body[table] else { panic!("the table: {}", kinds(&s)) };
    assert_eq!((t.rows.len(), t.rows[0].cells.len(), t.rows[0].cells[0].blocks.len()), (1, 2, 1));
    assert!(!text(&s).contains("cell"));
}

#[test]
fn the_text_before_keeps_its_section() {
    let landscape = || Some(Box::new(SectionProps { landscape: true, ..Default::default() }));
    let mut s = session("One\nTwo\nThree\nFour");
    s.doc.para_mut(StoryRef::Body, &kition_doc_doc::Path::top(1)).unwrap().section = landscape();
    delete(&mut s, 1, 2);
    assert_eq!(text(&s), "One\nFour");
    assert!(s.doc.body[0].as_para().unwrap().section.as_ref().is_some_and(|s| s.landscape), "the break moved to the text before");
    // A section all of whose text goes, goes with it.
    delete(&mut s, 0, 0);
    assert_eq!((text(&s).as_str(), s.doc.sections().len()), ("Four", 1));
    // All of the document: the one paragraph that stays ends no section of its own.
    let mut s = session("One\nTwo");
    s.doc.para_mut(StoryRef::Body, &kition_doc_doc::Path::top(0)).unwrap().section = landscape();
    delete(&mut s, 0, 1);
    assert_eq!((text(&s).as_str(), s.doc.sections().len()), ("", 1));
}

/// `select.paragraph` ends at the start of the next paragraph, none of whose text it has.
#[test]
fn a_selection_that_ends_where_a_paragraph_starts_leaves_that_one() {
    let mut s = session("One\nTwo\nThree\n\nFive");
    s.run("caret.set", &json!({ "pos": { "block": 1, "off": 1 } })).unwrap();
    s.run("select.paragraph", &json!({})).unwrap();
    s.run("paragraph.delete", &json!({})).unwrap();
    assert_eq!(text(&s), "One\nThree\n\nFive");
    // An empty paragraph named last is one of them: its start is its end.
    delete(&mut s, 1, 2);
    assert_eq!(text(&s), "One\nFive");
}

#[test]
fn tracked_the_paragraphs_are_marked_and_go_when_accepted() {
    let mut s = session("One\nTwo\nThree\nFour");
    s.run("change.track", &json!({ "value": true })).unwrap();
    delete(&mut s, 1, 2);
    assert_eq!(text(&s), "One\nTwo\nThree\nFour", "marked, not gone");
    s.run("change.acceptAll", &json!({})).unwrap();
    assert_eq!(text(&s), "One\nFour");
}

/// Once a tracked deletion is accepted, the paragraph after it is as it was: a heading that goes
/// makes no heading of the text below it.
#[test]
fn accepting_a_deletion_leaves_the_next_paragraph_its_formatting() {
    let mut s = session("Title\nBody\nEnd");
    s.run("caret.set", &json!({ "pos": { "block": 0, "off": 0 } })).unwrap();
    s.run("paragraph.set", &json!({ "props": { "style": "Heading1", "align": "center" } })).unwrap();
    let body = s.doc.body[1].as_para().unwrap().props.clone();
    s.run("change.track", &json!({ "value": true })).unwrap();
    delete(&mut s, 0, 0);
    s.run("change.acceptAll", &json!({})).unwrap();
    assert_eq!(text(&s), "Body\nEnd");
    assert_eq!(s.doc.body[0].as_para().unwrap().props, body);
    // Enter in an empty heading, rejected, is another matter: the heading was there first.
    let mut s = session("");
    s.run("paragraph.set", &json!({ "props": { "style": "Heading1" } })).unwrap();
    s.run("change.track", &json!({ "value": true })).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("change.rejectAll", &json!({})).unwrap();
    assert_eq!((s.doc.body.len(), s.doc.body[0].as_para().unwrap().props.style.as_deref()), (1, Some("Heading1")));
}
