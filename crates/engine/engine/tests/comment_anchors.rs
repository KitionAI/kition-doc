//! Comment anchors for a host that keeps comment threads itself (Kit UI protocol 2.6 section 7k,
//! capability `comment-anchors`; feature `doc.review.host-comments`): the selection becomes an
//! anchor the host stores (`comment.anchor`), and the host's anchor is found again in this view
//! (`comment.locate`) through typing before it and inside it, new and deleted paragraphs, page
//! breaks, Word's own comments, a co-editor's edits, and without a KDM state.

use kition_doc_engine::doc::{Document, InlineObject, Pos, StoryRef};
use kition_doc_engine::{Selection, Session};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A document of three paragraphs, with its KDM state, as a host session has.
fn new_session() -> Session {
    let mut s = Session::new(Document::new());
    for (i, t) in ["Alpha paragraph one.", "Beta paragraph two, with a quoted passage here.", "Gamma paragraph three."].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.newParagraph", json!({}));
        }
        run(&mut s, "text.insert", json!({ "text": t }));
    }
    s.version().unwrap_or_else(|e| panic!("{e}"));
    s
}

fn caret_at(s: &mut Session, block: usize, off: usize) {
    let pos = serde_json::to_value(Pos::body(block, off)).unwrap_or_default();
    run(s, "caret.set", json!({ "pos": pos }));
}

fn type_at(s: &mut Session, block: usize, off: usize, text: &str) {
    caret_at(s, block, off);
    run(s, "text.insert", json!({ "text": text }));
}

/// The anchor a host stores for a comment on `text`: what `comment.anchor` answers, without the
/// view's own `at`.
fn anchor_on(s: &mut Session, text: &str) -> Value {
    run(s, "select.text", json!({ "text": text }));
    let mut anchor = run(s, "comment.anchor", json!({}));
    assert!(anchor.is_object(), "an anchor for {text:?}: {anchor}");
    assert!(anchor["at"].is_object(), "the view places the selection: {anchor}");
    if let Some(map) = anchor.as_object_mut() {
        map.remove("at");
    }
    anchor
}

fn locate(s: &mut Session, anchor: &Value) -> Value {
    let mut found = run(s, "comment.locate", json!({ "anchors": [anchor] }));
    found.as_array_mut().map(|list| list.remove(0)).unwrap_or(Value::Null)
}

fn peer(a: &mut Session) -> Session {
    let mut b = Session::new(Document::new());
    let blobs = a.blobs().unwrap_or_else(|e| panic!("{e}"));
    b.open_snapshot(&a.snapshot().unwrap_or_else(|e| panic!("{e}")), blobs).unwrap_or_else(|e| panic!("{e}"));
    b
}

fn send(from: &mut Session, to: &mut Session) {
    let since = to.version().unwrap_or_else(|e| panic!("{e}"));
    to.add_blobs(&from.blobs().unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    to.import_changes(&from.export_changes(&since).unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_selection_becomes_an_anchor_of_kdm_state_ids_a_range_and_its_quote() {
    let mut s = new_session();
    let anchor = anchor_on(&mut s, "quoted passage");
    let ids = anchor["ids"].as_array().cloned().unwrap_or_default();
    assert_eq!(ids.len(), 1, "one paragraph: {anchor}");
    assert!(ids[0].as_str().is_some_and(|id| !id.starts_with("doc:")), "a KDM state id: {anchor}");
    assert_eq!(anchor["quote"], "quoted passage");
    let start = anchor["range"]["start"].as_u64().unwrap_or(u64::MAX);
    assert_eq!(start, "Beta paragraph two, with a ".chars().count() as u64);
    assert_eq!(anchor["range"]["end"].as_u64(), Some(start + "quoted passage".len() as u64));
    assert_eq!(anchor["page"], "page:1", "a page by its part id, counted from 1");
    let found = locate(&mut s, &anchor);
    assert_eq!(found["found"], true);
    assert_eq!(found["exact"], true);
    assert_eq!(found["text"], "quoted passage");
    assert_eq!(found["page"], "page:1");
    assert!(!found["rects"].as_array().cloned().unwrap_or_default().is_empty(), "a highlight: {found}");
    assert!(found["at"]["height"].as_f64().unwrap_or(0.0) > 0.0, "a marker's place: {found}");
}

#[test]
fn a_caret_is_no_anchor() {
    let mut s = new_session();
    caret_at(&mut s, 1, 3);
    assert_eq!(run(&mut s, "comment.anchor", json!({})), Value::Null);
}

#[test]
fn the_anchor_follows_typing_before_it_in_its_paragraph() {
    let mut s = new_session();
    let anchor = anchor_on(&mut s, "quoted passage");
    let before = locate(&mut s, &anchor)["at"]["x"].as_f64().unwrap_or(0.0);
    type_at(&mut s, 1, 0, "Some words typed first. ");
    let found = locate(&mut s, &anchor);
    assert_eq!(found["found"], true, "{found}");
    assert_eq!(found["text"], "quoted passage", "the same words: {found}");
    assert_ne!(found["at"]["x"].as_f64().unwrap_or(0.0), before, "the marker moved with the text");
}

#[test]
fn the_anchor_follows_paragraphs_added_and_deleted_before_it() {
    let mut s = new_session();
    let anchor = anchor_on(&mut s, "quoted passage");
    caret_at(&mut s, 0, 0);
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({ "text": "A new first paragraph." }));
    let found = locate(&mut s, &anchor);
    assert_eq!(
        (found["found"].clone(), found["exact"].clone(), found["text"].clone()),
        (json!(true), json!(true), json!("quoted passage")),
        "{found}"
    );
    // Delete the first two paragraphs ("A new first paragraph." and "Alpha paragraph one.").
    run(&mut s, "select.text", json!({ "text": "A new first paragraph." }));
    let pos = serde_json::to_value(Pos::body(2, 0)).unwrap_or_default();
    run(&mut s, "caret.set", json!({ "pos": pos, "extend": true }));
    run(&mut s, "text.delete", json!({}));
    let found = locate(&mut s, &anchor);
    assert_eq!((found["found"].clone(), found["text"].clone()), (json!(true), json!("quoted passage")), "{found}");
}

#[test]
fn an_edit_inside_the_quote_keeps_the_anchor_around_it() {
    let mut s = new_session();
    let anchor = anchor_on(&mut s, "quoted passage");
    run(&mut s, "select.text", json!({ "text": "quoted" }));
    run(&mut s, "select.collapse", json!({ "end": true }));
    run(&mut s, "text.insert", json!({ "text": " and much longer" }));
    let found = locate(&mut s, &anchor);
    assert_eq!(found["found"], true, "{found}");
    assert_eq!(found["exact"], false);
    assert_eq!(found["text"], "quoted and much longer passage", "{found}");
}

#[test]
fn deleted_text_leaves_the_anchor_where_it_was_and_a_deleted_paragraph_loses_it() {
    let mut s = new_session();
    let anchor = anchor_on(&mut s, "quoted passage");
    run(&mut s, "select.text", json!({ "text": "quoted passage" }));
    run(&mut s, "text.delete", json!({}));
    let found = locate(&mut s, &anchor);
    assert_eq!(found["found"], true, "its paragraph is still there: {found}");
    assert_eq!(found["exact"], false);
    assert!(!found["text"].as_str().unwrap_or("").contains("quoted"), "{found}");

    let gone = anchor_on(&mut s, "Gamma paragraph three.");
    // From the end of the paragraph before it to its end.
    caret_at(&mut s, 1, "Beta paragraph two, with a  here.".len());
    let end = serde_json::to_value(Pos::body(2, "Gamma paragraph three.".len())).unwrap_or_default();
    run(&mut s, "caret.set", json!({ "pos": end, "extend": true }));
    run(&mut s, "text.delete", json!({}));
    assert_eq!(locate(&mut s, &gone)["found"], false, "its paragraph and its words are gone");
}

#[test]
fn the_anchor_moves_to_the_next_page_with_its_text() {
    let mut s = new_session();
    let anchor = anchor_on(&mut s, "Gamma paragraph three.");
    assert_eq!(locate(&mut s, &anchor)["page"], "page:1");
    caret_at(&mut s, 0, 0);
    run(&mut s, "page.insertBreak", json!({}));
    let found = locate(&mut s, &anchor);
    assert_eq!(found["exact"], true, "{found}");
    assert_eq!(found["page"], "page:2", "{found}");
    let pages: Vec<String> =
        found["rects"].as_array().cloned().unwrap_or_default().iter().filter_map(|r| r["page"].as_str().map(str::to_owned)).collect();
    assert!(!pages.is_empty() && pages.iter().all(|p| p == "page:2"), "highlighted on the second page: {found}");
}

#[test]
fn a_selection_across_paragraphs_anchors_all_of_them() {
    let mut s = new_session();
    run(&mut s, "select.text", json!({ "text": "one." }));
    let first = run(&mut s, "presence.caret", json!({}))["caret"].clone();
    let end = serde_json::to_value(Pos::body(1, "Beta".len())).unwrap_or_default();
    run(&mut s, "caret.set", json!({ "pos": end, "extend": true }));
    let anchor = run(&mut s, "comment.anchor", json!({}));
    assert_eq!(anchor["quote"], "one.\nBeta");
    assert_eq!(anchor["ids"].as_array().map(Vec::len), Some(2), "{anchor}");
    assert_eq!(anchor["ids"][0], first["object"]);
    let start = anchor["range"]["start"].as_u64().unwrap_or(0);
    assert_eq!(anchor["range"]["end"].as_u64(), Some(start + "one.\nBeta".chars().count() as u64));
    type_at(&mut s, 0, 0, "Before. ");
    let found = locate(&mut s, &anchor);
    assert_eq!(found["text"], "one.\nBeta", "{found}");
    let rects = found["rects"].as_array().cloned().unwrap_or_default();
    assert!(rects.len() >= 2, "both lines highlighted: {found}");
}

/// A quote holds the beginning of a long selection: the anchor is found over all of it, where it was and
/// where typing before it moved it to.
#[test]
fn a_selection_longer_than_a_quote_is_found_whole() {
    let mut s = new_session();
    let long = "0123456789".repeat(80);
    type_at(&mut s, 1, 0, &long);
    let anchor = anchor_on(&mut s, &long);
    assert_eq!(anchor["quote"].as_str().map(str::len), Some(500), "{anchor}");
    let found = locate(&mut s, &anchor);
    assert_eq!((found["text"].as_str(), &found["exact"]), (Some(long.as_str()), &json!(true)), "{found}");
    type_at(&mut s, 1, 0, "Before ");
    let found = locate(&mut s, &anchor);
    assert_eq!(found["text"].as_str(), Some(long.as_str()), "{found}");
}

#[test]
fn comments_read_from_a_docx_leave_the_anchor_alone() {
    let mut s = new_session();
    let anchor = anchor_on(&mut s, "quoted passage");
    // A Word comment on a word inside the quote: its anchors are not text.
    run(&mut s, "select.text", json!({ "text": "passage" }));
    run(&mut s, "comment.add", json!({ "body": "A native comment" }));
    let found = locate(&mut s, &anchor);
    assert_eq!((found["found"].clone(), found["text"].clone()), (json!(true), json!("quoted passage")), "{found}");
    // And a hosted anchor made over a Word comment quotes only the text.
    run(&mut s, "select.text", json!({ "text": "quoted" }));
    let end = s.doc.para(StoryRef::Body, &kition_doc_engine::doc::Path::top(1)).map_or(0, |p| p.scalar_len() - " here.".len());
    let end = serde_json::to_value(Pos::body(1, end)).unwrap_or_default();
    run(&mut s, "caret.set", json!({ "pos": end, "extend": true }));
    let over = run(&mut s, "comment.anchor", json!({}));
    assert_eq!(over["quote"], "quoted passage", "{over}");
    assert_eq!(locate(&mut s, &over)["exact"], true);
}

#[test]
fn a_co_editor_finds_the_anchor_after_both_edited() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    let anchor = anchor_on(&mut a, "quoted passage");
    // One after the other: the co-editor types, then this view.
    type_at(&mut b, 1, 0, "Their words. ");
    send(&mut b, &mut a);
    type_at(&mut a, 2, 0, "Mine. ");
    send(&mut a, &mut b);
    for s in [&mut a, &mut b] {
        let found = locate(s, &anchor);
        assert_eq!((found["found"].clone(), found["text"].clone()), (json!(true), json!("quoted passage")), "{found}");
    }
}

#[test]
fn without_a_kdm_state_the_anchor_counts_in_the_body_text() {
    // A document as opened, before any edit made its KDM state.
    let mut s = Session::new(Document::from_text("Alpha paragraph one.\nBeta paragraph two, with a quoted passage here.\nGamma paragraph three."));
    assert!(s.kdm().is_none(), "no KDM state yet");
    let anchor = anchor_on(&mut s, "paragraph three");
    assert_eq!(anchor["ids"], json!(["doc:body"]));
    let start = ("Alpha paragraph one.\nBeta paragraph two, with a quoted passage here.\nGamma ").chars().count() as u64;
    assert_eq!(anchor["range"]["start"].as_u64(), Some(start), "{anchor}");
    assert_eq!(locate(&mut s, &anchor)["exact"], true);
    type_at(&mut s, 0, 0, "More. ");
    let found = locate(&mut s, &anchor);
    assert_eq!((found["found"].clone(), found["text"].clone()), (json!(true), json!("paragraph three")), "{found}");
    // An edit right in its middle, with offsets that no longer say where it is.
    run(&mut s, "select.text", json!({ "text": "Gamma paragraph" }));
    run(&mut s, "select.collapse", json!({ "end": true }));
    run(&mut s, "text.insert", json!({ "text": ", fast" }));
    let found = locate(&mut s, &anchor);
    assert_eq!((found["found"].clone(), found["text"].clone()), (json!(true), json!("paragraph, fast three")), "{found}");
}

#[test]
fn an_anchor_of_another_document_or_malformed_is_not_found() {
    let mut s = new_session();
    let list = run(
        &mut s,
        "comment.locate",
        json!({ "anchors": [
            { "ids": ["no-such-object"], "range": { "start": 0, "end": 4 } },
            { "ids": [], "quote": "nowhere in this text" },
            { "ids": ["doc:body"], "range": { "start": 99999, "end": 3 }, "quote": "zzz" },
            "junk",
        ] }),
    );
    let found: Vec<Value> = list.as_array().cloned().unwrap_or_default().iter().map(|f| f["found"].clone()).collect();
    assert_eq!(found, vec![json!(false), json!(false), json!(false), json!(false)]);
    // Ids this KDM state does not have (a KDM state made again, without the one the anchor was made
    // on): the quote is found where it is.
    let quoted = locate(&mut s, &json!({ "ids": ["elsewhere"], "quote": "Gamma" }));
    assert_eq!((quoted["found"].clone(), quoted["text"].clone()), (json!(true), json!("Gamma")), "{quoted}");
}

#[test]
fn a_moved_suggestion_counts_the_picture_at_its_new_place() {
    let mut s = Session::new(Document::new());
    let letters = "a".repeat(499);
    type_at(&mut s, 0, 0, &format!("{letters}bX"));
    let mut picture = Vec::new();
    image::RgbaImage::new(4, 4).write_to(&mut std::io::Cursor::new(&mut picture), image::ImageFormat::Png).unwrap();
    caret_at(&mut s, 0, letters.len());
    run(&mut s, "image.insert", json!({ "data": kition_doc_engine::cmd::insert::base64_encode(&picture) }));
    let end = 500 + kition_doc_engine::doc::para::OBJ.len_utf8();
    s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, end) };
    let anchor = run(&mut s, "comment.anchor", json!({}));
    assert_eq!(anchor["range"], json!({ "start": 0, "end": 501 }));
    type_at(&mut s, 0, 0, "12");
    assert_eq!(locate(&mut s, &anchor)["text"], format!("{letters}b"));
    let added = run(&mut s, "comment.add", json!({ "body": "Shorter", "anchor": anchor, "suggest": { "text": "New" } }));
    run(&mut s, "comment.accept", json!({ "id": added["id"] }));
    run(&mut s, "change.acceptAll", json!({}));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "12NewX");
}

/// A range counts the pictures in it and a quote leaves them out: a selection longer than a quote, with a
/// picture in it, is found to its end and no further, and so is what a suggestion on it replaces.
#[test]
fn a_long_selection_with_a_picture_in_it_ends_where_it_ended() {
    let half = "0123456789".repeat(25);
    let mut picture = Vec::new();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut picture), image::ImageFormat::Png)
        .unwrap();
    let mut made = Session::new(Document::new());
    run(&mut made, "text.insert", json!({ "text": format!("{half}{half}X") }));
    caret_at(&mut made, 0, half.len());
    run(&mut made, "image.insert", json!({ "data": kition_doc_engine::cmd::insert::base64_encode(&picture) }));
    let end = 2 * half.len() + kition_doc_engine::doc::para::OBJ.len_utf8();
    let plain = Session::new(made.doc.clone());
    assert!(made.kdm().is_some() && plain.kdm().is_none(), "with a KDM state, and without one");
    for mut s in [made, plain] {
        s.sel = Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, end) };
        let anchor = run(&mut s, "comment.anchor", json!({}));
        assert_eq!(anchor["quote"].as_str().map(str::len), Some(500), "{anchor}");
        assert_eq!(anchor["range"], json!({ "start": 0, "end": 501 }), "the picture counts: {anchor}");
        let found = locate(&mut s, &anchor);
        assert_eq!(found["text"].as_str(), Some(format!("{half}{half}").as_str()), "{found}");
        let suggested = run(&mut s, "comment.add", json!({ "body": "Shorter", "anchor": anchor, "suggest": { "text": "Digits. " } }));
        run(&mut s, "comment.accept", json!({ "id": suggested["id"] }));
        run(&mut s, "change.acceptAll", json!({}));
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Digits. X");
    }
}

/// An anchor goes back to the text and the pictures it was given for: to a picture alone, which has no
/// words to find it by, and to one at either end of the words; and with the comments already there.
#[test]
fn an_anchor_given_back_keeps_the_picture_at_its_end() {
    let mut picture = Vec::new();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut picture), image::ImageFormat::Png)
        .unwrap();
    let mut made = Session::new(Document::new());
    run(&mut made, "text.insert", json!({ "text": "abcdef" }));
    caret_at(&mut made, 0, 3);
    run(&mut made, "image.insert", json!({ "data": kition_doc_engine::cmd::insert::base64_encode(&picture) }));
    let start = made.doc.clone();
    let threads = |s: &mut Session| -> Vec<Value> {
        let listed = run(s, "comment.list", json!({}));
        listed.as_array().or_else(|| listed["threads"].as_array()).unwrap().clone()
    };
    let place = |anchor: &Value| (anchor["range"].clone(), anchor["quote"].clone());
    for (from, to, quote) in
        [(3, 4, Value::Null), (0, 3, json!("abc")), (0, 4, json!("abc")), (3, 7, json!("def")), (4, 7, json!("def")), (2, 5, json!("cd"))]
    {
        let mut plain = Session::new(start.clone());
        assert!(made.kdm().is_some() && plain.kdm().is_none(), "with a KDM state, and without one");
        for s in [&mut made, &mut plain] {
            run(s, "select.range", json!({ "anchor": { "block": 0, "off": from }, "focus": { "block": 0, "off": to } }));
            let anchor = run(s, "comment.anchor", json!({}));
            assert_eq!(place(&anchor), (json!({ "start": from, "end": to }), quote.clone()), "{anchor}");
            let body = format!("{from} to {to}");
            run(s, "comment.add", json!({ "anchor": anchor, "body": body }));
            let listed = threads(s);
            let thread = listed.iter().find(|thread| thread["comments"][0]["body"] == body).unwrap();
            assert_eq!(place(&thread["anchor"]), place(&anchor), "{thread}");
        }
    }
    // Moved to where another is, and back: each of them is where it was.
    let given = threads(&mut made);
    assert_eq!(given.len(), 6);
    for (thread, other) in given.iter().flat_map(|thread| given.iter().map(move |other| (thread, other))) {
        for to in [other, thread] {
            run(&mut made, "comment.move", json!({ "id": thread["id"], "anchor": to["anchor"] }));
            for now in threads(&mut made) {
                let wanted = if now["id"] == thread["id"] { to } else { given.iter().find(|thread| thread["id"] == now["id"]).unwrap() };
                assert_eq!(place(&now["anchor"]), place(&wanted["anchor"]), "{now}");
            }
        }
    }
}

/// Backspace joins two paragraphs, and Enter parts one: each half keeps its own object, in whose text an
/// anchor counts. Given back, it is where it was read, on the picture too; and a range written by hand
/// counts the paragraph as it reads.
#[test]
fn an_anchor_goes_back_into_joined_and_parted_paragraphs() {
    let mut picture = Vec::new();
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255]))
        .write_to(&mut std::io::Cursor::new(&mut picture), image::ImageFormat::Png)
        .unwrap();
    let mut joined = Session::new(Document::new());
    run(&mut joined, "text.insert", json!({ "text": "ab" }));
    run(&mut joined, "text.newParagraph", json!({}));
    run(&mut joined, "text.insert", json!({ "text": "cd" }));
    caret_at(&mut joined, 1, 1);
    run(&mut joined, "image.insert", json!({ "data": kition_doc_engine::cmd::insert::base64_encode(&picture) }));
    joined.version().unwrap();
    caret_at(&mut joined, 1, 0);
    run(&mut joined, "text.backspace", json!({}));
    let mut parted = Session::new(Document::new());
    run(&mut parted, "text.insert", json!({ "text": "Hello world" }));
    parted.version().unwrap();
    caret_at(&mut parted, 0, 6);
    run(&mut parted, "text.newParagraph", json!({}));
    parted.version().unwrap();
    let place = |anchor: &Value| (anchor["ids"].clone(), anchor["range"].clone(), anchor["quote"].clone());
    // Where it is selected (block and character), what is there, and the range by hand from the first paragraph.
    let in_joined = [((0, 3), (0, 4), Value::Null, (3, 4)), ((0, 2), (0, 3), json!("c"), (2, 3)), ((0, 1), (0, 5), json!("bcd"), (1, 5))];
    let in_parted = [((0, 1), (0, 5), json!("ello"), (1, 5)), ((1, 0), (1, 2), json!("wo"), (7, 9)), ((0, 4), (1, 1), json!("o \nw"), (4, 8))];
    for (mut s, places) in [(joined, in_joined), (parted, in_parted)] {
        let blocks = s.kdm().unwrap().model().ids().body.iter().map(|block| block.object.as_str().to_owned()).collect::<Vec<_>>();
        for (from, to, quote, (start, end)) in places {
            let at = |(block, off): (usize, usize)| json!({ "block": block, "off": off });
            run(&mut s, "select.range", json!({ "anchor": at(from), "focus": at(to) }));
            let anchor = run(&mut s, "comment.anchor", json!({}));
            assert_eq!(anchor["quote"], quote, "{anchor}");
            let made = run(&mut s, "comment.add", json!({ "anchor": anchor, "body": "Here" }));
            let listed =
                |s: &mut Session| run(s, "comment.list", json!({})).as_array().unwrap().iter().find(|t| t["id"] == made["id"]).unwrap().clone();
            assert_eq!(place(&listed(&mut s)["anchor"]), place(&anchor));
            let elsewhere = json!({ "ids": [blocks[0]], "range": { "start": 0, "end": 1 } });
            let by_hand = json!({ "ids": blocks, "range": { "start": start, "end": end } });
            let as_read = json!({ "ids": anchor["ids"], "range": anchor["range"] });
            for given in [&anchor, &by_hand, &as_read] {
                run(&mut s, "comment.move", json!({ "anchor": elsewhere, "id": made["id"] }));
                run(&mut s, "comment.move", json!({ "anchor": given, "id": made["id"] }));
                assert_eq!(place(&listed(&mut s)["anchor"]), place(&anchor), "{given}");
            }
            run(&mut s, "comment.delete", json!({ "id": made["id"] }));
        }
    }
}

/// A comment can be on a point between two words, where a file has the end of its range alone. The
/// anchor it is listed with is a place for another comment, and to move one to. The same point without
/// the page, and a point no comment is on, are none.
#[test]
fn an_anchor_on_a_point_goes_back_where_a_comment_is_on_it() {
    let mut s = new_session();
    let mut doc = s.doc.clone();
    let words = anchor_on(&mut s, "quoted");
    run(&mut s, "comment.add", json!({ "anchor": words, "body": "On a point" }));
    let id = *s.doc.comments.keys().next().unwrap();
    (doc.comments, doc.parts) = (s.doc.comments.clone(), s.doc.parts.clone());
    doc.insert_object(&Pos::body(1, 15), InlineObject::CommentEnd { id }, &Default::default()).unwrap();
    let mut s = Session::new(doc);
    s.version().unwrap();
    let listed = |s: &mut Session, i: usize| run(s, "comment.list", json!({}))[i]["anchor"].clone();
    let point = listed(&mut s, 0);
    assert!(point["quote"].is_null() && point["range"]["start"] == point["range"]["end"] && point["page"] == "page:1", "{point}");
    let made = run(&mut s, "comment.add", json!({ "anchor": point, "body": "Here too" }))["id"].clone();
    assert_eq!([listed(&mut s, 0), listed(&mut s, 1)], [point.clone(), point.clone()]);
    run(&mut s, "comment.move", json!({ "anchor": { "ids": point["ids"], "range": { "start": 0, "end": 4 } }, "id": made }));
    assert_eq!(listed(&mut s, 0)["quote"], "Beta");
    run(&mut s, "comment.move", json!({ "anchor": point, "id": made }));
    let threads = run(&mut s, "comment.list", json!({}));
    assert_eq!([&threads[0]["anchor"], &threads[1]["anchor"]], [&point, &point]);
    let mut alone = point.clone();
    alone.as_object_mut().unwrap().remove("page");
    let mut beside = point;
    beside["range"] = json!({ "start": 2, "end": 2 });
    for anchor in [alone, beside] {
        let refused = s.run("comment.add", &json!({ "anchor": anchor, "body": "Nowhere" })).unwrap_err().to_string();
        assert!(refused.contains("the end is after the start"), "{anchor}: {refused}");
        assert_eq!(run(&mut s, "comment.list", json!({})), threads);
    }
}
