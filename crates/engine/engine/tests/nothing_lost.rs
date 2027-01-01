//! An edit takes away nothing it was not asked to: a suggestion replaces the text it quotes and not
//! the picture beside it, a paste that comes to nothing leaves the selection, and text too big for a
//! table is not cut to fit one.

use std::sync::Arc;

use kition_doc_engine::Session;
use kition_doc_engine::doc::para::InlineObject;
use kition_doc_engine::doc::{Block, Cell, Document, Paragraph, Path, Pos, StoryRef, Table, para_block};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn select(s: &mut Session, block: usize, from: usize, to: usize) {
    s.sel = kition_doc_engine::Selection { anchor: Pos::body(block, from), focus: Pos::body(block, to) };
}

fn pictures(s: &Session) -> usize {
    s.doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| &p.objects).filter(|o| matches!(o, InlineObject::Image { .. })).count()
}

/// `text` with a picture at byte `at`.
fn with_picture(text: &str, at: usize) -> Session {
    // One white pixel.
    const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4//8/AAX+Av4N70a4AAAAAElFTkSuQmCC";
    let mut s = Session::new(Document::from_text(text));
    s.sel = kition_doc_engine::Selection::caret(Pos::body(0, at));
    run(&mut s, "image.insert", json!({ "data": PIXEL }));
    assert_eq!(pictures(&s), 1);
    s
}

/// A picture right after (or before) the text a suggestion quotes is not that text: accepted, and
/// the changes accepted, it is still there.
#[test]
fn an_accepted_suggestion_leaves_the_picture_beside_its_text() {
    for (text, at, from, to) in [("abcD", 3, 0, 3), ("Dabc", 1, 4, 7)] {
        let mut s = with_picture(text, at);
        select(&mut s, 0, from, to);
        let anchor = run(&mut s, "comment.anchor", json!({}));
        assert_eq!(anchor["quote"], "abc");
        let id = run(&mut s, "comment.add", json!({ "body": "Better", "name": "Ann", "anchor": anchor, "suggest": { "text": "XYZ" } }))["id"].clone();
        run(&mut s, "comment.accept", json!({ "id": id }));
        run(&mut s, "change.acceptAll", json!({}));
        assert_eq!(s.doc.plain_text(StoryRef::Body), text.replace("abc", "XYZ"));
        assert_eq!(pictures(&s), 1, "{text}: the picture was not in the suggestion");
    }
}

/// No copy, or explicitly empty text, cannot stand in for selected words. A space can.
#[test]
fn empty_paste_keeps_the_selection() {
    for command in ["edit.pasteText", "edit.pasteMerge", "edit.paste"] {
        let mut s = Session::new(Document::from_text("Keep"));
        select(&mut s, 0, 0, 4);
        let selection = s.sel.clone();
        for params in [json!({}), json!({ "text": "" })] {
            let error = s.run(command, &params).unwrap_err().to_string();
            assert!(error.contains("clipboard"), "{command}: {error}");
            assert_eq!(s.doc.plain_text(StoryRef::Body), "Keep");
            assert_eq!(s.sel, selection);
        }
        run(&mut s, command, json!({ "text": " " }));
        assert_eq!(s.doc.plain_text(StoryRef::Body), " ");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Keep");
    }
}

/// A picture has no plain text but is a valid formatted copy. A matching text copy still keeps its bold.
#[test]
fn empty_paste_checks_keep_copied_pictures_and_formatting() {
    let mut s = with_picture("Keep", 4);
    let end = s.doc.end_of(StoryRef::Body).off;
    select(&mut s, 0, 4, end);
    assert_eq!(run(&mut s, "edit.copy", json!({}))["text"], "");
    select(&mut s, 0, 0, 4);
    for command in ["edit.pasteText", "edit.pasteMerge"] {
        assert!(s.run(command, &json!({})).is_err());
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Keep");
        assert_eq!(pictures(&s), 1);
    }
    run(&mut s, "edit.paste", json!({ "text": "" }));
    assert_eq!(pictures(&s), 2);

    let mut s = Session::new(Document::from_text("A B"));
    select(&mut s, 0, 0, 1);
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "edit.copy", json!({}));
    select(&mut s, 0, 2, 3);
    run(&mut s, "edit.paste", json!({ "text": "A" }));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "A A");
    assert_eq!(s.doc.body[0].as_para().unwrap().props_of_char(2).bold, Some(true));
}

/// A web page whose only content is a picture the clipboard gives the address of: nothing comes of
/// it, so the selected text stays; the clipboard's plain text goes in when it has some.
#[test]
fn a_paste_that_comes_to_nothing_keeps_the_selection() {
    let html = r#"<html><body><!--StartFragment--><img src="https://example.com/picture.png"><!--EndFragment--></body></html>"#;
    let mut s = Session::new(Document::from_text("Keep this sentence."));
    select(&mut s, 0, 0, 19);
    let error = s.run("edit.pasteSpecial", &json!({ "as": "html", "html": html })).unwrap_err().to_string();
    assert!(error.contains("picture"), "{error}");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Keep this sentence.");
    assert!(!s.sel.is_collapsed(), "still selected");
    run(&mut s, "edit.pasteSpecial", json!({ "as": "html", "html": html, "text": "https://example.com/picture.png" }));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "https://example.com/picture.png");
}

/// More columns or rows than a table can have: refused, and the text stays as it is.
#[test]
fn text_too_big_for_a_table_is_not_converted() {
    let wide = (1..=64).map(|n| n.to_string()).collect::<Vec<_>>().join("\t");
    let tall = vec!["x"; 32_768].join("\n");
    for (text, limit) in [(wide, "63 columns"), (tall, "32767 rows")] {
        let mut s = Session::new(Document::from_text(&text));
        let last = s.doc.body.len() - 1;
        s.sel = kition_doc_engine::Selection { anchor: Pos::body(0, 0), focus: s.doc.end_of(StoryRef::Body) };
        let error = s.run("table.fromText", &json!({ "separator": "tab" })).unwrap_err().to_string();
        assert!(error.contains(limit), "{error}");
        assert_eq!((s.doc.body.len() - 1, s.doc.plain_text(StoryRef::Body) == text), (last, true));
    }
    let most = (1..=63).map(|n| n.to_string()).collect::<Vec<_>>().join("\t");
    let mut s = Session::new(Document::from_text(&most));
    run(&mut s, "table.fromText", json!({ "separator": "tab" }));
    assert_eq!(s.doc.body[0].as_table().unwrap().rows[0].cells.len(), 63);
}

/// Spreadsheet Table takes all of a CSV or leaves the selection alone, even when its widest row comes last.
#[test]
fn a_spreadsheet_too_big_to_insert_leaves_the_selection() {
    let wide = format!("A,B\n{}last", ",".repeat(63));
    let tall = format!("{}last", "x\r\n".repeat(1000));
    for (csv, limit) in [(wide, "63 columns"), (tall, "1000 rows")] {
        let mut s = Session::new(Document::from_text("Keep"));
        select(&mut s, 0, 0, 4);
        let selection = s.sel.clone();
        let error = s.run("spreadsheet.insert", &json!({ "csv": csv })).unwrap_err().to_string();
        assert!(error.contains(limit), "{error}");
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Keep");
        assert_eq!(s.sel, selection);
    }
}

/// A quoted comma is part of a value, including at the last column.
#[test]
fn a_spreadsheet_at_the_insert_limits_keeps_its_last_cell() {
    let wide = format!("{}\"last, cell\"", ",".repeat(62));
    let tall = format!("{}last", "x\r\n".repeat(999));
    for (csv, rows, columns, last) in [(wide, 1, 63, "last, cell"), (tall, 1000, 1, "last")] {
        let mut s = Session::new(Document::new());
        run(&mut s, "spreadsheet.insert", json!({ "csv": csv }));
        let reopened = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
        let t = reopened.body[0].as_table().unwrap();
        assert_eq!((t.rows.len(), t.cols()), (rows, columns));
        assert_eq!(t.rows[rows - 1].cells[columns - 1].blocks[0].as_para().unwrap().plain_text(), last);
    }
}

fn paragraphs(s: &Session) -> Vec<String> {
    s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect()
}

/// With changes tracked, all the words of a paragraph deleted are the words and not the paragraph:
/// accepted, it is there and empty, and rejected, it has its words again.
#[test]
fn a_paragraph_emptied_while_tracking_stays() {
    for (answer, left) in [("change.acceptAll", ["One", "", "Three"]), ("change.rejectAll", ["One", "Two", "Three"])] {
        let mut s = Session::new(Document::from_text("One\nTwo\nThree"));
        run(&mut s, "change.track", json!({ "value": true }));
        select(&mut s, 1, 0, 3);
        run(&mut s, "text.delete", json!({}));
        assert_eq!(paragraphs(&s), ["One", "Two", "Three"], "marked");
        run(&mut s, answer, json!({}));
        assert_eq!(paragraphs(&s), left, "{answer}");
    }
}

/// Words typed in an empty paragraph while changes are tracked, and rejected: the paragraph was there.
#[test]
fn an_empty_paragraph_stays_when_the_words_typed_in_it_are_rejected() {
    for (answer, left) in [("change.acceptAll", ["One", "Two", "Three"]), ("change.rejectAll", ["One", "", "Three"])] {
        let mut s = Session::new(Document::from_text("One\n\nThree"));
        run(&mut s, "change.track", json!({ "value": true }));
        select(&mut s, 1, 0, 0);
        run(&mut s, "text.insert", json!({ "text": "Two" }));
        run(&mut s, answer, json!({}));
        assert_eq!(paragraphs(&s), left, "{answer}");
    }
}

/// What `file.compare` marks is the difference: accepted, the document is the revised one, and
/// rejected, it is the original, paragraph for paragraph.
#[test]
fn a_comparison_accepted_is_the_revised_text_and_rejected_the_original() {
    let texts = [
        "One\nTwo\nThree",
        "One\nThree",
        "Two\nThree",
        "One\nTwo",
        "One",
        "One\n\nThree",
        "One\nTwo\nThree\nFour\nFive",
        "Zero\nOne\nTwo\nThree",
        "One\nOther\nThree",
    ];
    for original in texts {
        for revised in texts {
            for (answer, left) in [("change.acceptAll", revised), ("change.rejectAll", original)] {
                let mut s = Session::new(Document::from_text(original));
                run(&mut s, "file.compare", json!({ "text": revised }));
                run(&mut s, answer, json!({}));
                assert_eq!(paragraphs(&s).join("\n"), left, "{original:?} against {revised:?}, {answer}");
            }
        }
    }
}

/// An empty paragraph that came before a heading and is rejected leaves the heading one.
#[test]
fn a_heading_stays_one_when_the_empty_paragraph_before_it_is_rejected() {
    let mut s = Session::new(Document::from_text("Heading\nText"));
    select(&mut s, 0, 0, 0);
    run(&mut s, "paragraph.style", json!({ "style": "Heading1" }));
    let heading = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().props.clone();
    assert!(heading.style.is_some());
    run(&mut s, "file.compare", json!({ "text": "\nHeading\nText" }));
    assert_eq!(paragraphs(&s), ["", "Heading", "Text"]);
    run(&mut s, "change.rejectAll", json!({}));
    assert_eq!(paragraphs(&s), ["Heading", "Text"]);
    assert_eq!(s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().props, heading);
}

/// Converting the outer table keeps the inner rows, then the rest of the cell and its neighbour.
#[test]
fn conversion_keeps_the_text_of_nested_tables() {
    let mut s = Session::new(Document::new());
    run(&mut s, "table.insert", json!({ "cells": [["Tail", "Right"]] }));
    run(&mut s, "table.insert", json!({ "cells": [["A", "B"], ["C", "D"]] }));
    let file = kition_doc_docx::write(&s.doc).unwrap();
    for (separator, sep) in [("tab", "\t"), ("comma", ","), ("paragraph", "\n")] {
        let mut s = Session::new(kition_doc_docx::read(&file).unwrap());
        s.sel = kition_doc_engine::Selection::caret(Pos::new(StoryRef::Body, Path(vec![0, 0, 1, 0]), 0));
        let before = s.doc.plain_text(StoryRef::Body);
        run(&mut s, "table.toText", json!({ "separator": separator }));
        let expected = format!("A{sep}B\nC{sep}D\nTail{sep}Right\n");
        assert_eq!(s.doc.plain_text(StoryRef::Body), expected, "{separator}");
        let reopened = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(reopened.plain_text(StoryRef::Body), expected);
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.plain_text(StoryRef::Body), before);
        assert!(s.doc.body[0].as_table().unwrap().rows[0].cells[0].blocks[0].as_table().is_some());
    }
}

/// The text of a table keeps the look of its words, its pictures and its fields, in the file too, and
/// one Undo brings the table back.
#[test]
fn conversion_keeps_the_pictures_and_the_look_of_the_words() {
    use kition_doc_engine::doc::props::CharProps;
    let heading = CharProps { bold: Some(true), size: Some(18.0), font: Some("Lora".into()), ..CharProps::default() };
    let red = CharProps { color: Some(kition_doc_doc::props::Rgb(0xC0, 0, 0x20).into()), italic: Some(true), ..CharProps::default() };
    let mut s = with_picture("Logo ", 5);
    let logo = s.doc.body[0].as_para().unwrap().clone();
    let mut doc = std::mem::replace(&mut s.doc, Document::new());
    let mut table = Table::new(2, 2, 300.0);
    table.rows[0].cells[0].blocks = vec![para_block(logo)];
    table.rows[0].cells[1].blocks = vec![
        para_block(Paragraph::with_text("Harbour works", heading.clone()).styled("Heading1")),
        para_block(Paragraph::with_text("Quay wall", red.clone())),
    ];
    table.rows[1].cells[1].blocks = vec![para_block(Paragraph::with_text("Total", red.clone()))];
    doc.body = vec![Arc::new(Block::Table(table)), para_block(Paragraph::with_text("After", CharProps::default()))];
    for (separator, lines) in [
        ("tab", vec!["Logo \u{fffc}\tHarbour works", "Quay wall", "\tTotal", "After"]),
        ("comma", vec!["Logo \u{fffc},Harbour works", "Quay wall", ",Total", "After"]),
        ("paragraph", vec!["Logo \u{fffc}", "Harbour works", "Quay wall", "", "Total", "After"]),
    ] {
        let mut s = Session::new(doc.clone());
        s.sel = kition_doc_engine::Selection::caret(Pos::new(StoryRef::Body, Path(vec![0, 0, 0, 0]), 0));
        let before = s.doc.body.clone();
        run(&mut s, "table.toText", json!({ "separator": separator }));
        let reopened = kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap();
        for doc in [&s.doc, &reopened] {
            let paragraphs: Vec<&Paragraph> = doc.body.iter().filter_map(|b| b.as_para()).collect();
            assert_eq!(paragraphs.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), lines, "{separator}");
            let look = |words: &str| {
                let (p, at) = paragraphs.iter().find_map(|p| p.text.find(words).map(|at| (p, at))).unwrap();
                p.props_of_char(at).clone()
            };
            let title = look("Harbour works");
            assert_eq!((title.bold, title.size, title.font), (heading.bold, heading.size, heading.font.clone()), "{separator}");
            for words in ["Quay wall", "Total"] {
                assert_eq!((look(words).color, look(words).italic), (red.color.clone(), red.italic), "{separator}: {words}");
            }
            let Some(InlineObject::Image { media, .. }) = paragraphs[0].objects.first() else { panic!("{separator}: no picture") };
            assert!(!doc.media[media].is_empty());
            if separator == "paragraph" {
                assert_eq!(paragraphs[1].props.style.as_deref(), Some("Heading1"));
            }
        }
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.body, before, "{separator}: one step");
    }
}

/// At the file's nesting limit the innermost text is still there. Beyond it the table stays whole.
#[test]
fn conversion_keeps_the_innermost_words_at_the_depth_limit() {
    use kition_doc_doc::MAX_TABLE_DEPTH;
    for depth in [MAX_TABLE_DEPTH, MAX_TABLE_DEPTH + 1] {
        let mut table = Table::new(1, 1, 100.0);
        table.rows[0].cells[0] = Cell::with_text("Deep");
        for _ in 1..depth {
            let mut outer = Table::new(1, 1, 100.0);
            outer.rows[0].cells[0].blocks.insert(0, Arc::new(Block::Table(table)));
            table = outer;
        }
        let mut doc = Document::new();
        doc.body.insert(0, Arc::new(Block::Table(table)));
        let mut s = Session::new(doc);
        s.sel = kition_doc_engine::Selection::caret(Pos::new(StoryRef::Body, Path(vec![0, 0, 0, 1]), 0));
        if depth == MAX_TABLE_DEPTH {
            run(&mut s, "table.toText", json!({}));
            assert_eq!(paragraphs(&s)[0], "Deep");
        } else {
            let before = s.doc.body.clone();
            assert!(s.run("table.toText", &json!({})).is_err());
            assert_eq!(s.doc.body, before);
        }
    }
}

/// A text, a table and a text.
fn with_table() -> Document {
    let mut d = Document::from_text("One\nTwo");
    let mut table = Table::new(1, 2, 300.0);
    table.rows[0].cells[1] = Cell::with_text("In a cell");
    d.body.insert(1, Arc::new(Block::Table(table)));
    d
}

/// Text is compared; the tables stay where they are, and the answer says how many are others in the
/// revised document.
#[test]
fn a_comparison_keeps_the_tables() {
    let folder = std::env::temp_dir().join(format!("kition-doc-compare-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("revised.docx");
    let compare = |revised: &Document| {
        std::fs::write(&path, kition_doc_engine::io::save_bytes("revised.docx", revised).unwrap()).unwrap();
        let mut s = Session::new(with_table());
        let answer = run(&mut s, "file.compare", json!({ "path": path }));
        (s, answer)
    };
    let table = with_table().body[1].clone();
    // The same document: no change, and the same body.
    let (s, answer) = compare(&with_table());
    assert_eq!((&answer["changes"], &answer["tablesNotCompared"]), (&json!(0), &json!(0)));
    assert_eq!(s.doc.body, with_table().body);
    // Other words in the table, and in the text after it.
    let mut other = with_table();
    let Block::Table(cells) = Arc::make_mut(&mut other.body[1]) else { panic!() };
    cells.rows[0].cells[0] = Cell::with_text("New");
    other.para_mut(StoryRef::Body, &Path::top(2)).unwrap().insert_text(3, " and three", &Default::default()).unwrap();
    let (mut s, answer) = compare(&other);
    assert_eq!((&answer["changes"], &answer["tablesNotCompared"]), (&json!(1), &json!(1)));
    assert_eq!(s.doc.body[1], table);
    run(&mut s, "change.acceptAll", json!({}));
    assert_eq!((s.doc.body.len(), &s.doc.body[1], s.doc.plain_text(StoryRef::Body).ends_with("Two and three")), (3, &table, true));
    // A document without one.
    let mut s = Session::new(with_table());
    let answer = run(&mut s, "file.compare", json!({ "text": "Zero\nOne" }));
    assert_eq!(answer["tablesNotCompared"], 1);
    run(&mut s, "change.rejectAll", json!({}));
    assert_eq!(s.doc.body, with_table().body);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A changed paragraph is marked in place: what stands in it and the look of its words stay.
#[test]
fn a_comparison_keeps_what_a_changed_paragraph_holds() {
    let mut s = with_picture("One two three four", 4);
    s.doc.body.push(para_block(Paragraph::with_text("Last", Default::default())));
    s.sel = kition_doc_engine::Selection::caret(Pos::body(0, 3));
    run(&mut s, "footnote.insert", json!({ "text": "A note" }));
    s.sel = kition_doc_engine::Selection::caret(Pos::body(0, 0));
    run(&mut s, "paragraph.style", json!({ "style": "Heading1" }));
    let of = |s: &Session| s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().clone();
    let at = of(&s).text.find("three").unwrap();
    select(&mut s, 0, at, at + 5);
    run(&mut s, "format.bold", json!({ "value": true }));
    let before = of(&s);
    assert_eq!(before.objects.len(), 2);
    let answer = run(&mut s, "file.compare", json!({ "text": "One 2 three 4\nLast" }));
    assert_eq!(answer["changes"], 1);
    let after = of(&s);
    assert_eq!((&after.objects, &after.props), (&before.objects, &before.props));
    let look = |p: &Paragraph, word: &str| p.props_of_char(p.text.find(word).unwrap()).clone();
    assert_eq!(look(&after, "three").bold, Some(true));
    assert!(look(&after, "2").ins.is_some() && look(&after, "2").bold != Some(true) && look(&after, "two").del.is_some());
    for at in after.object_offsets() {
        assert!(after.props_of_char(at).del.is_none(), "it was not compared");
    }
    let mut accepted = s;
    let mut rejected = Session::new(accepted.doc.clone());
    run(&mut accepted, "change.acceptAll", json!({}));
    run(&mut rejected, "change.rejectAll", json!({}));
    assert_eq!((of(&accepted).plain_text().as_str(), of(&accepted).objects), ("One 2 three 4", before.objects.clone()));
    assert_eq!((of(&rejected).text, of(&rejected).objects, of(&rejected).runs), (before.text, before.objects, before.runs));
}

/// Each changed paragraph of a stretch is compared with the one that stands in its place, so each keeps
/// its picture and its style; when there are fewer of them, with the one it is most like.
#[test]
fn a_comparison_keeps_what_every_changed_paragraph_of_a_stretch_holds() {
    let style = |s: &Session, block: usize| s.doc.para(StoryRef::Body, &Path::top(block)).unwrap().props.style.clone();
    for (revised, changes, heading) in
        [("Six\nSeven\nLast", 2, 0), ("The first line, longer\nLast", 2, 0), ("A line before\nThe first line!\nOther\nLast", 3, 1)]
    {
        let mut s = with_picture("The first line\nSecond\nLast", 5);
        s.sel = kition_doc_engine::Selection::caret(Pos::body(0, 0));
        run(&mut s, "paragraph.style", json!({ "style": "Heading1" }));
        let (before, first) = (s.doc.body.clone(), style(&s, 0));
        assert!(first.is_some());
        assert_eq!(run(&mut s, "file.compare", json!({ "text": revised }))["changes"], changes, "{revised}");
        let mut rejected = Session::new(s.doc.clone());
        run(&mut s, "change.acceptAll", json!({}));
        assert_eq!((paragraphs(&s).join("\n").as_str(), pictures(&s)), (revised, 1));
        for block in 0..s.doc.body.len() {
            let of = s.doc.para(StoryRef::Body, &Path::top(block)).unwrap();
            assert_eq!((style(&s, block) == first, of.objects.len()), (block == heading, usize::from(block == heading)), "{revised}: {block}");
        }
        run(&mut rejected, "change.rejectAll", json!({}));
        assert_eq!(rejected.doc.body, before, "{revised}");
    }
}

/// A field or an equation in a changed word stays one: the words around it are what is another.
#[test]
fn a_comparison_keeps_the_fields_and_equations_in_a_changed_word() {
    let field = |code: &str, result: &str| InlineObject::Field {
        instr: code.into(),
        result: result.into(),
        locked: false,
        code_runs: Vec::new(),
        code_fields: Vec::new(),
    };
    let equation = InlineObject::Equation { linear: "x=1".into(), display: false, math: Default::default(), uid: 0 };
    let with = |text: &str, objects: &[(usize, InlineObject)]| {
        let mut p = Paragraph::with_text(text, Default::default());
        // From the last to the first, so that the places before stay.
        for (at, object) in objects.iter().rev() {
            p.insert_object(*at, object.clone(), &Default::default()).unwrap();
        }
        let mut d = Document::from_text("");
        d.body = vec![para_block(p)];
        d
    };
    let of = |s: &Session| s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().clone();
    let folder = std::env::temp_dir().join(format!("kition-doc-compare-fields-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("revised.docx");
    std::fs::write(&path, kition_doc_engine::io::save_bytes("revised.docx", &with("By  there", &[(3, field("AUTHOR", "Ben"))])).unwrap()).unwrap();
    let (page, pages) = (field("PAGE", "1"), field("NUMPAGES", "1"));
    let moved = folder.join("moved.docx");
    std::fs::write(
        &moved,
        kition_doc_engine::io::save_bytes("moved.docx", &with("keep these Page: end  too", &[(16, page.clone()), (21, field("AUTHOR", "Ben"))]))
            .unwrap(),
    )
    .unwrap();
    for (text, objects, revised, accepted, stays) in [
        ("Page:", vec![(5, page.clone())], json!({ "text": "Sheet:1" }), "Sheet:1", vec![page.clone()]),
        ("Given: here", vec![(6, equation.clone())], json!({ "text": "Taken:x=1 here" }), "Taken:x=1 here", vec![equation.clone()]),
        (
            "第页，共页",
            vec![(3, page.clone()), (12, pages.clone())],
            json!({ "text": "1、第1页，总共1页" }),
            "1、第1页，总共1页",
            vec![page.clone(), pages.clone()],
        ),
        // What it says is no part of another number.
        ("Page:", vec![(5, page.clone())], json!({ "text": "Page:10" }), "Page:10", vec![]),
        // The same field stays the field, whatever it said when the other document was saved.
        ("By  here", vec![(3, field("AUTHOR", "Ann"))], json!({ "path": path }), "By Ann there", vec![field("AUTHOR", "Ann")]),
        // One that stands elsewhere there, or that this document has not, is a field where it comes.
        (
            "Page: keep these end",
            vec![(5, page.clone())],
            json!({ "path": moved }),
            "keep these Page:1 end Ben too",
            vec![page.clone(), field("AUTHOR", "Ben")],
        ),
    ] {
        let mut s = Session::new(with(text, &objects));
        let before = of(&s);
        assert_eq!(run(&mut s, "file.compare", revised.clone())["changes"], 1, "{revised}");
        let mut rejected = Session::new(s.doc.clone());
        run(&mut s, "change.acceptAll", json!({}));
        assert_eq!((of(&s).plain_text().as_str(), of(&s).objects), (accepted, stays), "{revised}");
        run(&mut rejected, "change.rejectAll", json!({}));
        assert_eq!((of(&rejected).text, of(&rejected).objects), (before.text, before.objects), "{revised}");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn matched_words_and_paragraphs_distinguish_objects_from_their_text() {
    let folder = std::env::temp_dir().join(format!("kition-doc-compare-matches-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("revised.json");
    let field = InlineObject::Field { instr: "PAGE".into(), result: "1".into(), locked: false, code_runs: vec![], code_fields: vec![] };
    let equation = InlineObject::Equation { linear: "x=1".into(), display: false, math: Default::default(), uid: 0 };
    for object in [field, equation] {
        let shown = object.plain_text();
        let with = |text: &str, at: usize| {
            let mut doc = Document::from_text(text);
            doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().insert_object(at, object.clone(), &Default::default()).unwrap();
            doc
        };
        for (original, revised) in [
            (with(&format!("Page: keep these Page:{shown} end"), 5), with("keep these Page: end", 16)),
            (Document::from_text(&format!("Page:{shown} end")), with("Page: end", 5)),
            (with("Page: end", 5), Document::from_text(&format!("Page:{shown} end"))),
            (with(&format!("Page: Page:{shown}"), 5), with(&format!("Page:{shown} Page:"), 11 + shown.len())),
        ] {
            std::fs::write(&path, kition_doc_engine::io::save_bytes("revised.json", &revised).unwrap()).unwrap();
            let mut s = Session::new(original.clone());
            assert_eq!(run(&mut s, "file.compare", json!({ "path": path }))["changes"], 1);
            let mut rejected = Session::new(s.doc.clone());
            for (session, command, expected) in [(&mut s, "change.acceptAll", &revised), (&mut rejected, "change.rejectAll", &original)] {
                run(session, command, json!({}));
                let p = session.doc.para(StoryRef::Body, &Path::top(0)).unwrap();
                let want = expected.para(StoryRef::Body, &Path::top(0)).unwrap();
                assert_eq!(p.text, want.text, "{command}");
                assert_eq!(p.objects, want.objects, "{command}");
            }
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A whole paragraph before a table that went, or came, leaves no blank one when that is settled.
#[test]
fn a_comparison_leaves_no_blank_paragraph_before_a_table() {
    let folder = std::env::temp_dir().join(format!("kition-doc-compare-table-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("revised.docx");
    let mut longer = with_table();
    longer.body.insert(1, para_block(Paragraph::with_text("Before the table", Default::default())));
    for (original, revised) in [(&longer, &with_table()), (&with_table(), &longer)] {
        std::fs::write(&path, kition_doc_engine::io::save_bytes("revised.docx", revised).unwrap()).unwrap();
        for (answer, left) in [("change.acceptAll", revised), ("change.rejectAll", original)] {
            let mut s = Session::new(original.clone());
            assert_eq!(run(&mut s, "file.compare", json!({ "path": path }))["changes"], 1);
            run(&mut s, answer, json!({}));
            assert_eq!(s.doc.plain_text(StoryRef::Body), left.plain_text(StoryRef::Body), "{answer}");
            assert_eq!(s.doc.body.len(), left.body.len(), "{answer}");
        }
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Two tables with the same words and another picture are not the same.
#[test]
fn a_comparison_counts_a_table_with_another_picture() {
    let folder = std::env::temp_dir().join(format!("kition-doc-compare-picture-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = |name: &str, picture: &[u8]| {
        let mut d = with_table();
        d.media.insert("image1.png".into(), Arc::new(picture.to_vec()));
        let Block::Table(table) = Arc::make_mut(&mut d.body[1]) else { panic!() };
        let mut p = Paragraph::with_text("Seen", Default::default());
        p.insert_object(0, InlineObject::new_image("image1.png", 20.0, 10.0), &Default::default()).unwrap();
        table.rows[0].cells[0].blocks = vec![para_block(p)];
        let path = folder.join(name);
        std::fs::write(&path, kition_doc_engine::io::save_bytes(name, &d).unwrap()).unwrap();
        path
    };
    // Two pictures that are not the same bytes; the second is the first with a byte after its end.
    let one = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89".to_vec();
    let other = [one.as_slice(), &[0][..]].concat();
    let original = file("original.docx", &one);
    for (revised, count) in [(file("same.docx", &one), 0), (file("other.docx", &other), 1)] {
        let mut s = Session::new(kition_doc_engine::io::open_path(&original).unwrap());
        assert_eq!(pictures_in_tables(&s), 1);
        let answer = run(&mut s, "file.compare", json!({ "path": revised }));
        assert_eq!((&answer["changes"], &answer["tablesNotCompared"]), (&json!(0), &json!(count)), "{revised:?}");
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

fn pictures_in_tables(s: &Session) -> usize {
    let cells = s.doc.body.iter().filter_map(|b| b.as_table()).flat_map(|t| &t.rows).flat_map(|row| &row.cells);
    let objects = cells.flat_map(|cell| &cell.blocks).filter_map(|b| b.as_para()).flat_map(|p| &p.objects);
    objects.filter(|o| matches!(o, InlineObject::Image { .. })).count()
}

/// However long the document is, nothing of it is left out.
#[test]
fn a_long_document_is_compared_to_its_end() {
    let lines = |n: usize| (0..n).map(|i| format!("Line {i}")).collect::<Vec<_>>();
    let compare = |original: &[String], revised: &[String]| {
        let mut s = Session::new(Document::from_text(&original.join("\n")));
        let answer = run(&mut s, "file.compare", json!({ "text": revised.join("\n") }));
        (s, answer["changes"].as_u64().unwrap())
    };
    let original = lines(4001);
    let (s, changes) = compare(&original, &original);
    assert_eq!((changes, paragraphs(&s).len()), (0, 4001));
    // The first and the last are others.
    let mut revised = original.clone();
    revised[0] = "First".into();
    revised[4000] = "End".into();
    for (answer, left) in [("change.acceptAll", &revised), ("change.rejectAll", &original)] {
        let (mut s, changes) = compare(&original, &revised);
        assert_eq!(changes, 2);
        run(&mut s, answer, json!({}));
        assert_eq!(&paragraphs(&s), left, "{answer}");
    }
}

#[test]
fn a_compared_paragraph_brings_its_picture_note_and_list() {
    use kition_doc_engine::doc::{ListKind, PartKind, para::NoteKind, props::NumRef};
    let picture = |red: u8| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(1, 1, image::Rgba([red, 0, 0, 255])).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    };
    let file = |text: &str, at: usize, note: &str, list: ListKind, tag: u8| {
        let mut d = Document::from_text(text);
        let key = d.add_media(picture(tag), "png");
        let id = d.add_part(PartKind::Footnote, Document::from_text(note).body);
        let num = d.numbering.add_list(list);
        let p = d.para_mut(StoryRef::Body, &Path::top(at)).unwrap();
        p.props.numbering = Some(NumRef { num, level: 0 });
        p.insert_object(0, InlineObject::NoteRef { kind: NoteKind::Footnote, id, custom: String::new() }, &Default::default()).unwrap();
        p.insert_object(0, InlineObject::new_image(&key, 10.0, 10.0), &Default::default()).unwrap();
        d
    };
    let old = file("Start\nEnd", 0, "First", ListKind::Bullet, 1);
    let new = file("Start\nAdded\nEnd", 1, "Second", ListKind::Numbered, 2);
    let path = std::env::temp_dir().join(format!("kition-doc-compare-resources-{}.docx", std::process::id()));
    kition_doc_engine::io::save_path(&path, &new).unwrap();
    let mut s = Session::new(old);
    run(&mut s, "file.compare", json!({ "path": path }));
    std::fs::remove_file(path).unwrap();
    let mut rejected = Session::new(s.doc.clone());
    run(&mut rejected, "change.rejectAll", json!({}));
    assert_eq!(rejected.doc.plain_text(StoryRef::Body), "Start\nEnd");
    run(&mut s, "change.acceptAll", json!({}));
    let bytes = kition_doc_engine::io::save_bytes("result.docx", &s.doc).unwrap();
    let read = kition_doc_engine::io::open_bytes("result.docx", &bytes).unwrap();
    for d in [&s.doc, &read] {
        for (at, note, tag, bullet) in [(0, "First", 1, true), (1, "Second", 2, false)] {
            let p = d.para(StoryRef::Body, &Path::top(at)).unwrap();
            let [InlineObject::Image { media, .. }, InlineObject::NoteRef { id, .. }] = p.objects.as_slice() else { panic!("{:?}", p.objects) };
            assert_eq!(d.media[media].as_slice(), picture(tag));
            assert_eq!(d.plain_text(StoryRef::Part(*id)), note);
            let num = p.props.numbering.unwrap().num;
            assert_eq!(d.numbering.level(num, 0).unwrap().format == kition_doc_engine::doc::section::NumFormat::Bullet, bullet);
        }
    }
}
