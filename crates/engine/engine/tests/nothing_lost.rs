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
