//! An edit takes away nothing it was not asked to: a suggestion replaces the text it quotes and not
//! the picture beside it, a paste that comes to nothing leaves the selection, and text too big for a
//! table is not cut to fit one.

use kition_doc_engine::Session;
use kition_doc_engine::doc::para::InlineObject;
use kition_doc_engine::doc::{Document, Pos, StoryRef};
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
