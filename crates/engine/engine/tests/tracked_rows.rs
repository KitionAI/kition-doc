//! Table rows and cells inserted, deleted or merged as a tracked change: accepting and rejecting
//! them, one by one and all at once.

use std::io::Read;
use std::sync::Arc;

use kition_doc_doc::para::NoteKind;
use kition_doc_doc::props::VMerge;
use kition_doc_doc::table::Table;
use kition_doc_doc::{
    Block, Document, InlineObject, Paragraph, PartKind, Path, Pos, Revision, RevisionKind, Run, StoryRef, Wrapper, WrapperKind, para_block,
};
use kition_doc_engine::Session;
use serde_json::{Value, json};

const BY: &str = r#"w:author="Ana" w:date="2026-01-02T03:04:05Z""#;

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn text(text: &str) -> Paragraph {
    Paragraph::with_text(text, Default::default())
}

/// `before`, a table of `rows` rows and two columns with a text in every cell, `after`.
fn doc(rows: usize) -> Document {
    let mut d = Document::new();
    let mut t = Table::new(rows, 2, 200.0);
    for (r, row) in t.rows.iter_mut().enumerate() {
        for (c, cell) in row.cells.iter_mut().enumerate() {
            cell.blocks = vec![para_block(text(&format!("r{r}c{c}")))];
        }
    }
    d.body = vec![para_block(text("before")), Arc::new(Block::Table(t)), para_block(text("after"))];
    for kind in [RevisionKind::Insert, RevisionKind::Delete] {
        d.revisions.push(Revision { kind, author: "Ana".into(), date: "2026-01-02T03:04:05Z".into() });
    }
    d
}

fn table(d: &mut Document) -> &mut Table {
    match Arc::make_mut(&mut d.body[1]) {
        Block::Table(t) => t,
        Block::Para(_) => panic!("no table"),
    }
}

/// Row `r` inserted (or deleted) with its text.
fn track(d: &mut Document, r: usize, inserted: bool) {
    let row = &mut table(d).rows[r];
    row.wrap.push(Wrapper::kept(1, format!("<{} {BY}/>", if inserted { "w:ins" } else { "w:del" })));
    for cell in &mut row.cells {
        for b in &mut cell.blocks {
            let Block::Para(p) = Arc::make_mut(b) else { continue };
            let set = |c: &mut kition_doc_doc::props::CharProps| if inserted { c.ins = Some(0) } else { c.del = Some(1) };
            p.runs.iter_mut().for_each(|r: &mut Run| set(&mut r.props));
            set(&mut p.mark);
        }
    }
}

/// The text of the table's rows, cells separated by `|`; none when there is no table.
fn rows(s: &Session) -> Vec<String> {
    let Some(t) = s.doc.body.iter().find_map(|b| b.as_table()) else { return Vec::new() };
    let text = |c: &kition_doc_doc::table::Cell| c.blocks.iter().filter_map(|b| b.as_para().map(|p| p.text.clone())).collect::<Vec<_>>().join("/");
    t.rows.iter().map(|r| r.cells.iter().map(text).collect::<Vec<_>>().join("|")).collect()
}

/// Whether anything in the table is still a tracked change.
fn tracked(s: &Session) -> bool {
    let text = s.doc.para_paths(StoryRef::Body).iter().any(|p| {
        let p = s.doc.para(StoryRef::Body, p).unwrap();
        p.mark.ins.or(p.mark.del).is_some() || p.runs.iter().any(|r| r.props.ins.or(r.props.del).is_some())
    });
    text || s.doc.body.iter().filter_map(|b| b.as_table()).any(|t| t.rows.iter().any(|r| r.is_tracked()))
}

fn caret(s: &mut Session, r: u32, c: u32) {
    s.sel = kition_doc_engine::Selection::caret(Pos { story: StoryRef::Body, path: kition_doc_doc::Path(vec![1, r, c, 0]), off: 1 });
}

/// All at once: an inserted row stays when accepted and goes when rejected, a deleted one the other
/// way round, and nothing of it is a tracked change any more.
#[test]
fn all_changes_settle_the_rows() {
    for (inserted, command, stays) in
        [(true, "change.acceptAll", true), (true, "change.rejectAll", false), (false, "change.acceptAll", false), (false, "change.rejectAll", true)]
    {
        let mut d = doc(3);
        track(&mut d, 1, inserted);
        let mut s = Session::new(d);
        run(&mut s, command, json!({}));
        let want: &[&str] = if stays { &["r0c0|r0c1", "r1c0|r1c1", "r2c0|r2c1"] } else { &["r0c0|r0c1", "r2c0|r2c1"] };
        assert_eq!(rows(&s), want, "{command}, inserted {inserted}");
        assert!(!tracked(&s), "{command}, inserted {inserted}");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(rows(&s).len(), 3, "undone");
        assert!(tracked(&s), "undone");
    }
}

/// At the caret: the row it is in, with its text, and no other.
#[test]
fn a_change_at_the_caret_settles_its_row() {
    for (inserted, command, stays) in
        [(true, "change.accept", true), (true, "change.reject", false), (false, "change.accept", false), (false, "change.reject", true)]
    {
        let mut d = doc(3);
        track(&mut d, 1, inserted);
        track(&mut d, 2, inserted);
        let mut s = Session::new(d);
        caret(&mut s, 1, 1);
        run(&mut s, command, json!({}));
        let want: &[&str] = if stays { &["r0c0|r0c1", "r1c0|r1c1", "r2c0|r2c1"] } else { &["r0c0|r0c1", "r2c0|r2c1"] };
        assert_eq!(rows(&s), want, "{command}, inserted {inserted}");
        let t = s.doc.body[1].as_table().unwrap();
        assert!(t.rows.last().unwrap().tracked().is_some(), "the other row waits");
        if stays {
            let p = t.rows[1].cells[0].blocks[0].as_para().unwrap();
            assert!(t.rows[1].tracked().is_none() && p.runs[0].props.ins.or(p.runs[0].props.del).is_none(), "{command}, inserted {inserted}");
        }
    }
}

/// A table whose every row goes is gone, and the document still ends in a paragraph.
#[test]
fn the_last_row_takes_the_table_with_it() {
    let mut d = doc(2);
    track(&mut d, 0, false);
    track(&mut d, 1, false);
    d.body = vec![d.body[1].clone()];
    for all in [true, false] {
        let mut s = Session::new(d.clone());
        if all {
            run(&mut s, "change.acceptAll", json!({}));
        } else {
            for _ in 0..2 {
                s.sel = kition_doc_engine::Selection::caret(Pos::new(StoryRef::Body, kition_doc_doc::Path(vec![0, 0, 0, 0]), 1));
                run(&mut s, "change.accept", json!({}));
            }
        }
        assert_eq!(s.doc.body.len(), 1, "all {all}");
        assert!(s.doc.body[0].as_para().is_some(), "all {all}");
    }
}

/// A selection takes a deleted row away only when the whole row is in it; rejecting the deletion of
/// some of its text keeps the row, which that text needs.
#[test]
fn a_selection_settles_the_rows_in_it() {
    let at = |r: u32, c: u32, off| Pos { story: StoryRef::Body, path: kition_doc_doc::Path(vec![1, r, c, 0]), off };
    let select = |s: &mut Session, a, b| s.sel = kition_doc_engine::Selection { anchor: a, focus: b };
    let before = Pos::new(StoryRef::Body, kition_doc_doc::Path(vec![0]), 0);
    let mut d = doc(3);
    track(&mut d, 1, false);
    let mut s = Session::new(d.clone());
    select(&mut s, before.clone(), at(1, 0, 4));
    run(&mut s, "change.accept", json!({}));
    assert_eq!(rows(&s), ["r0c0|r0c1", "|r1c1", "r2c0|r2c1"], "a row partly selected stays");
    assert!(s.doc.body[1].as_table().unwrap().rows[1].tracked().is_some());
    let mut s = Session::new(d.clone());
    select(&mut s, before, at(2, 0, 1));
    run(&mut s, "change.accept", json!({}));
    assert_eq!(rows(&s), ["r0c0|r0c1", "r2c0|r2c1"]);
    let mut s = Session::new(d);
    select(&mut s, at(1, 0, 0), at(1, 0, 4));
    run(&mut s, "change.reject", json!({}));
    assert!(s.doc.body[1].as_table().unwrap().rows[1].tracked().is_none(), "text that stays needs its row");
    run(&mut s, "change.acceptAll", json!({}));
    assert_eq!(rows(&s), ["r0c0|r0c1", "r1c0|", "r2c0|r2c1"]);
}

/// A row is one change with its text, whose author and time it names; Next selects it whole.
#[test]
fn a_tracked_row_is_one_change() {
    let mut d = doc(3);
    track(&mut d, 1, false);
    let mut s = Session::new(d);
    let list = run(&mut s, "change.list", json!({}));
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!((&list[0]["kind"], &list[0]["author"]), (&json!("delete"), &json!("Ana")));
    assert_eq!(list[0]["text"], "r1c0\nr1c1");
    s.sel = kition_doc_engine::Selection::caret(Pos::new(StoryRef::Body, kition_doc_doc::Path(vec![0]), 0));
    run(&mut s, "change.next", json!({}));
    assert_eq!((s.sel.anchor.path.0.clone(), s.sel.focus.path.0.clone()), (vec![1, 1, 0, 0], vec![1, 1, 1, 0]));
    run(&mut s, "change.accept", json!({}));
    assert_eq!(rows(&s), ["r0c0|r0c1", "r2c0|r2c1"]);
}

/// Cells inserted, deleted and merged over rows.
#[test]
fn cells_settle_as_rows_do() {
    let mark = |d: &mut Document, r: usize, c: usize, xml: &str| {
        let Block::Para(p) = Arc::make_mut(&mut table(d).rows[r].cells[c].blocks[0]) else { panic!() };
        p.wrap.push(Wrapper::kept(1, xml));
    };
    let mut d = doc(3);
    mark(&mut d, 0, 1, &format!("<w:cellIns {BY}/>"));
    mark(&mut d, 1, 1, &format!("<w:cellDel {BY}/>"));
    mark(&mut d, 2, 1, &format!(r#"<w:cellMerge {BY} w:vMerge="cont" w:vMergeOrig="rest"/>"#));
    table(&mut d).rows[2].cells[1].props.vmerge = VMerge::Continue;
    for (command, want, merge) in [
        ("change.acceptAll", ["r0c0|r0c1", "r1c0", "r2c0|r2c1"], VMerge::Continue),
        ("change.rejectAll", ["r0c0", "r1c0|r1c1", "r2c0|r2c1"], VMerge::Restart),
    ] {
        let mut s = Session::new(d.clone());
        run(&mut s, command, json!({}));
        assert_eq!(rows(&s), want, "{command}");
        assert!(!tracked(&s), "{command}");
        let t = s.doc.body[1].as_table().unwrap();
        assert_eq!(t.rows[2].cells[1].props.vmerge, merge, "{command}");
        assert!(t.rows.iter().all(|r| r.props.columns_after + r.cells.len() == 2), "{command}: the row says where it ends");
    }
    let mut s = Session::new(d);
    caret(&mut s, 1, 1);
    run(&mut s, "change.accept", json!({}));
    assert_eq!(rows(&s), ["r0c0|r0c1", "r1c0", "r2c0|r2c1"]);
}

/// A row made from a tracked one is a row of its own, not inserted or deleted as that one was.
#[test]
fn a_new_row_does_not_take_the_mark() {
    let mut d = doc(2);
    track(&mut d, 1, false);
    let mut s = Session::new(d);
    caret(&mut s, 1, 0);
    run(&mut s, "table.insertRowBelow", json!({}));
    let t = s.doc.body[1].as_table().unwrap();
    assert_eq!(t.rows.len(), 3);
    assert!(t.rows[1].tracked().is_some() && t.rows[2].tracked().is_none());
}

/// With Track Changes on, a deleted row stays, marked deleted with its text, until the change is
/// accepted; rejected, it is there as it was. A row the author inserted goes at once.
#[test]
fn a_row_deleted_while_tracking_can_be_rejected() {
    let deleted = || {
        let mut s = Session::new(doc(3));
        s.author = "Bo".into();
        run(&mut s, "change.track", json!({ "value": true }));
        caret(&mut s, 1, 0);
        run(&mut s, "table.deleteRow", json!({}));
        s
    };
    let mut s = deleted();
    assert_eq!(rows(&s).len(), 3, "the reviewer sees what was deleted");
    let list = run(&mut s, "change.list", json!({}));
    assert_eq!((list.as_array().unwrap().len(), &list[0]["kind"], &list[0]["author"]), (1, &json!("delete"), &json!("Bo")), "{list}");
    run(&mut s, "change.rejectAll", json!({}));
    assert_eq!(rows(&s), ["r0c0|r0c1", "r1c0|r1c1", "r2c0|r2c1"]);
    assert!(!tracked(&s));
    let mut s = deleted();
    run(&mut s, "change.acceptAll", json!({}));
    assert_eq!(rows(&s), ["r0c0|r0c1", "r2c0|r2c1"]);
    let mut s = deleted();
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(rows(&s), ["r0c0|r0c1", "r1c0|r1c1", "r2c0|r2c1"]);
    assert!(!tracked(&s));
}

/// Rows inserted while tracking, from the Layout tab and by Tab in the last cell, are insertions:
/// rejected they go, and their author deletes them without a trace.
#[test]
fn a_row_inserted_while_tracking_can_be_rejected() {
    for (command, r, c) in [("table.insertRowBelow", 0, 0), ("table.insertRowAbove", 1, 0), ("text.tab", 2, 1)] {
        let mut s = Session::new(doc(3));
        s.author = "Bo".into();
        run(&mut s, "change.track", json!({ "value": true }));
        caret(&mut s, r, c);
        run(&mut s, command, json!({}));
        assert_eq!(rows(&s).len(), 4, "{command}");
        assert_eq!(run(&mut s, "change.list", json!({}))[0]["kind"], "insert", "{command}");
        let mut own = Session::new(s.doc.clone());
        own.author = "Bo".into();
        own.sel = s.sel.clone();
        run(&mut own, "table.deleteRow", json!({}));
        assert_eq!(rows(&own).len(), 3, "{command}: its author's");
        run(&mut s, "change.rejectAll", json!({}));
        assert_eq!(rows(&s), ["r0c0|r0c1", "r1c0|r1c1", "r2c0|r2c1"], "{command}");
    }
}

/// The document's table: the story it is in and its place there.
fn place(d: &Document) -> (StoryRef, Path) {
    let parts = d.parts.iter().map(|(id, part)| (StoryRef::Part(*id), &part.blocks));
    let at = |(story, blocks): (StoryRef, &kition_doc_doc::Blocks)| Some((story, Path::top(blocks.iter().position(|b| b.as_table().is_some())?)));
    std::iter::once((StoryRef::Body, &d.body)).chain(parts).find_map(at).expect("a table")
}

/// The texts of the first cells of the table's rows, and the rows that are tracked, with whose change each is and when.
type Rows = (Vec<String>, Vec<(usize, &'static str, String, String)>);

fn seen(d: &Document) -> Rows {
    let (story, at) = place(d);
    let all = &d.table(story, &at).unwrap().rows;
    let texts = all.iter().map(|r| r.cells[0].blocks[0].as_para().unwrap().text.clone()).collect();
    let tracked = all.iter().enumerate().filter_map(|(i, r)| {
        let mark = r.tracked()?;
        let kind = if mark.kind() == WrapperKind::Inserted { "insert" } else { "delete" };
        Some((i, kind, mark.attr("w:author").unwrap(), mark.attr("w:date").unwrap()))
    });
    (texts, tracked.collect())
}

/// Part `name` of `file`, whose elements all are in a namespace.
fn part(file: &[u8], name: &str) -> String {
    let mut xml = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap().by_name(name).unwrap().read_to_string(&mut xml).unwrap();
    let names = xml.split('<').skip(1).filter_map(|tag| tag.split([' ', '/', '>']).next()).filter(|name| !name.is_empty() && !name.starts_with('?'));
    assert_eq!(names.filter(|name| !name.contains(':')).collect::<Vec<_>>(), Vec::<&str>::new(), "{xml}");
    xml
}

/// A row inserted or deleted while tracking is a tracked change in the .docx as well, in the text and in a note: the file
/// says whose it is and when. Opened again, and saved and opened once more, it is accepted and rejected as before.
#[test]
fn a_row_changed_while_tracking_is_tracked_in_the_file() {
    let author = "Bo \"B\" O'Hara & <Sons>";
    let (one, two, three) = ("r0c0", "r1c0", "r2c0");
    for (in_note, name) in [(false, "word/document.xml"), (true, "word/footnotes.xml")] {
        for (command, kind, element, row, accepted) in [
            ("table.insertRowBelow", "insert", "<w:ins ", 2, vec![one, two, "", three]),
            ("table.deleteRow", "delete", "<w:del ", 1, vec![one, three]),
        ] {
            let mut d = doc(3);
            if in_note {
                let table = d.body.remove(1);
                let id = d.add_part(PartKind::Footnote, vec![para_block(text("a note")), table, para_block(text("after"))]);
                d.insert_object(&Pos::body(0, 0), InlineObject::NoteRef { kind: NoteKind::Footnote, id, custom: String::new() }, &Default::default())
                    .unwrap();
            }
            let at = |d: &Document, row: usize| {
                let (story, mut path) = place(d);
                path.0.extend([row as u32, 0, 0]);
                kition_doc_engine::Selection::caret(Pos::new(story, path, 0))
            };
            let mut s = Session::new(d);
            s.author = author.into();
            run(&mut s, "change.track", json!({ "value": true }));
            s.sel = at(&s.doc, 1);
            run(&mut s, command, json!({}));
            let made = seen(&s.doc);
            let [(at_row, of_kind, by, date)] = &made.1[..] else { panic!("{command}: {made:?}") };
            assert_eq!((*at_row, *of_kind, by.as_str(), date.len()), (row, kind, author, "2026-01-02T03:04:05Z".len()), "{command}");

            let mut file = s.doc.clone();
            for _ in 0..2 {
                let saved = kition_doc_docx::write(&file).unwrap();
                let xml = part(&saved, name);
                let marked = xml.split("<w:trPr>").skip(1).filter(|rest| rest.split("</w:trPr>").next().unwrap().contains(element)).count();
                assert_eq!(marked, 1, "{command}, in a note {in_note}: {xml}");
                file = kition_doc_docx::read(&saved).unwrap();
                assert_eq!(seen(&file), made, "{command}, in a note {in_note}");
            }
            if !in_note {
                let list = run(&mut Session::new(file.clone()), "change.list", json!({}));
                assert_eq!(list.as_array().unwrap().len(), 1, "{command}: {list}");
                assert_eq!((&list[0]["kind"], &list[0]["author"], &list[0]["created"]), (&json!(kind), &json!(author), &json!(date)), "{command}");
            }
            for (answer, left) in [
                ("change.accept", &accepted),
                ("change.acceptAll", &accepted),
                ("change.reject", &vec![one, two, three]),
                ("change.rejectAll", &vec![one, two, three]),
            ] {
                let mut s = Session::new(file.clone());
                s.sel = at(&s.doc, row);
                run(&mut s, answer, json!({}));
                let (texts, tracked) = seen(&s.doc);
                assert_eq!(
                    (&texts.iter().map(String::as_str).collect::<Vec<_>>(), tracked.len()),
                    (left, 0),
                    "{command}, {answer}, in a note {in_note}"
                );
            }
            // Its author takes back the row that the file says is new.
            if kind == "insert" {
                let mut s = Session::new(file);
                s.author = author.into();
                s.sel = at(&s.doc, row);
                run(&mut s, "table.deleteRow", json!({}));
                assert_eq!(seen(&s.doc), (vec![one.into(), two.into(), three.into()], Vec::new()), "in a note {in_note}");
            }
        }
    }
}

/// Deleting the whole table while tracking marks every row.
#[test]
fn a_table_deleted_while_tracking_can_be_rejected() {
    for (command, params) in [("table.deleteTable", json!({})), ("text.delete", json!({}))] {
        let mut s = Session::new(doc(2));
        run(&mut s, "change.track", json!({ "value": true }));
        caret(&mut s, 0, 0);
        if command == "text.delete" {
            let end = Pos { story: StoryRef::Body, path: kition_doc_doc::Path(vec![1, 1, 1, 0]), off: 4 };
            s.sel = kition_doc_engine::Selection { anchor: s.sel.anchor.clone(), focus: end };
        }
        run(&mut s, command, params);
        assert_eq!(rows(&s).len(), 2, "{command}");
        let mut accepted = Session::new(s.doc.clone());
        run(&mut accepted, "change.acceptAll", json!({}));
        assert!(rows(&accepted).is_empty(), "{command}");
        run(&mut s, "change.rejectAll", json!({}));
        assert_eq!(rows(&s), ["r0c0|r0c1", "r1c0|r1c1"], "{command}");
    }
}

/// Without markup a deleted row takes no place, as deleted text takes none, and with markup it does.
#[test]
fn a_deleted_row_takes_no_place_without_markup() {
    let mut d = doc(3);
    track(&mut d, 1, false);
    let mut s = Session::new(d);
    let height = |s: &mut Session, markup: &str| {
        run(s, "change.markup", json!({ "value": markup }));
        let after = Pos::new(StoryRef::Body, kition_doc_doc::Path(vec![2]), 0);
        s.layout().caret_on(&after, 0).expect("the paragraph after the table").top
    };
    let (with, without) = (height(&mut s, "allMarkup"), height(&mut s, "noMarkup"));
    assert!(without < with - 5.0, "{without} of {with}");
}
