//! Text deleted as a tracked change is not in the document as it reads: it does not come back by
//! copying, does not count in a table's total, and takes no place in the pages a PDF's contents name.

use std::sync::Arc;

use kition_doc_engine::Session;
use kition_doc_engine::doc::para::InlineObject;
use kition_doc_engine::doc::table::Table;
use kition_doc_engine::doc::{Block, Document, Paragraph, Path, Pos, StoryRef};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn select(s: &mut Session, a: Pos, b: Pos) {
    s.sel = kition_doc_engine::Selection { anchor: a, focus: b };
}

/// "AXB", its X deleted while tracking, and an empty paragraph.
fn axb() -> Session {
    let mut s = Session::new(Document::from_text("AXB\n"));
    run(&mut s, "change.track", json!({ "value": true }));
    select(&mut s, Pos::body(0, 1), Pos::body(0, 2));
    run(&mut s, "text.delete", json!({}));
    s
}

/// Copied from a page that does not show it, a deleted word is not in the copy, neither its text nor
/// its formatted content, whether or not the paste is tracked.
#[test]
fn copying_without_markup_leaves_deleted_text_out() {
    for tracking in [true, false] {
        let mut s = axb();
        run(&mut s, "change.track", json!({ "value": tracking }));
        run(&mut s, "change.markup", json!({ "value": "noMarkup" }));
        select(&mut s, Pos::body(0, 0), Pos::body(0, 3));
        let copied = run(&mut s, "edit.copy", json!({}));
        assert_eq!(copied["text"], "AB");
        assert!(!copied["html"].as_str().unwrap().contains('X'), "{copied}");
        s.sel = kition_doc_engine::Selection::caret(Pos::body(1, 0));
        run(&mut s, "edit.paste", json!({ "text": "AB" }));
        run(&mut s, "change.acceptAll", json!({}));
        assert_eq!(s.doc.plain_text(StoryRef::Body), "AB\nAB", "tracking {tracking}");
    }
}

/// Copied with its markup shown and pasted while tracking, the deleted word is not inserted anew.
#[test]
fn a_tracked_paste_does_not_bring_deleted_text_back() {
    let mut s = axb();
    select(&mut s, Pos::body(0, 0), Pos::body(0, 3));
    run(&mut s, "edit.copy", json!({}));
    s.sel = kition_doc_engine::Selection::caret(Pos::body(1, 0));
    run(&mut s, "edit.paste", json!({}));
    run(&mut s, "change.acceptAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "AB\nAB");
}

/// A block of cells is copied without the deleted text too, and a deleted row is not copied.
#[test]
fn copying_cells_without_markup_leaves_deleted_text_out() {
    let mut d = Document::from_text("before\nafter");
    let mut t = Table::new(3, 2, 200.0);
    for (r, row) in t.rows.iter_mut().enumerate() {
        for (c, cell) in row.cells.iter_mut().enumerate() {
            cell.blocks = vec![kition_doc_engine::doc::para_block(Paragraph::with_text(&format!("x{r}{c}"), Default::default()))];
        }
    }
    d.body.insert(1, Arc::new(Block::Table(t)));
    let mut s = Session::new(d);
    let at = |r: u32, c: u32, off| Pos::new(StoryRef::Body, Path(vec![1, r, c, 0]), off);
    run(&mut s, "change.track", json!({ "value": true }));
    select(&mut s, at(0, 0, 0), at(0, 0, 1));
    run(&mut s, "text.delete", json!({}));
    s.sel = kition_doc_engine::Selection::caret(at(1, 0, 0));
    run(&mut s, "table.deleteRow", json!({}));
    run(&mut s, "change.markup", json!({ "value": "noMarkup" }));
    select(&mut s, at(0, 0, 0), at(2, 1, 3));
    assert_eq!(run(&mut s, "edit.copy", json!({}))["text"], "00\tx01\nx20\tx21");
}

/// "12" whose 1 is deleted counts as 2.
#[test]
fn a_total_leaves_deleted_digits_out() {
    let mut d = Document::from_text("before\nafter");
    let mut t = Table::new(2, 1, 200.0);
    t.rows[0].cells[0].blocks = vec![kition_doc_engine::doc::para_block(Paragraph::with_text("12", Default::default()))];
    d.body.insert(1, Arc::new(Block::Table(t)));
    let mut s = Session::new(d);
    let at = |r: u32, off| Pos::new(StoryRef::Body, Path(vec![1, r, 0, 0]), off);
    run(&mut s, "change.track", json!({ "value": true }));
    select(&mut s, at(0, 0), at(0, 1));
    run(&mut s, "text.delete", json!({}));
    s.sel = kition_doc_engine::Selection::caret(at(1, 0));
    run(&mut s, "table.formula", json!({ "formula": "=SUM(ABOVE)" }));
    let total = s.doc.para(StoryRef::Body, &Path(vec![1, 1, 0, 0])).unwrap().plain_text();
    assert_eq!(total, "2");
}

/// Pages pulled forward by a deletion: the page a contents entry shows in the PDF is the one its
/// heading is on there.
#[test]
fn a_printed_reference_names_the_page_without_the_deleted_text() {
    let mut d = Document::from_text(&format!("Contents\n{}\nHeading", "deleted ".repeat(3000)));
    let field = InlineObject::Field {
        instr: " PAGEREF _Toc1 \\h ".into(),
        result: "9".into(),
        locked: false,
        code_runs: Vec::new(),
        code_fields: Vec::new(),
    };
    d.insert_object(&Pos::body(0, 8), field, &Default::default()).unwrap();
    d.insert_object(&Pos::body(2, 0), InlineObject::BookmarkStart { name: "_Toc1".into() }, &Default::default()).unwrap();
    let mut s = Session::new(d);
    run(&mut s, "change.track", json!({ "value": true }));
    select(&mut s, Pos::body(1, 0), Pos::body(1, 8 * 3000));
    run(&mut s, "text.delete", json!({}));
    let shown = |hide| match &kition_doc_engine::print::printed(&s.doc, hide).unwrap().body[0].as_para().unwrap().objects[0] {
        InlineObject::Field { result, .. } => result.clone(),
        _ => panic!("the reference"),
    };
    assert_eq!(shown(true), "1", "in a PDF, which leaves the deleted text out");
    assert_ne!(shown(false), "1", "where the deleted text is shown");
    let error = s.run("file.export", &json!({ "format": "pdf", "pages": "2" })).unwrap_err().to_string();
    assert!(error.contains("1 page"), "the PDF has one page: {error}");
}
