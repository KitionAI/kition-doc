//! A position counts the characters of a paragraph's text as reads give it: the markers the view
//! keeps for a comment's range are none. So a position read before a comment is made means the same
//! place after it, a phrase is found whichever end of a comment or a bookmark is inside it, and what
//! is done to the text beside a comment is not done to one end of the comment.

use kition_doc_engine::Session;
use kition_doc_engine::doc::{Document, InlineObject, StoryRef};
use serde_json::{Value, json};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn select(s: &mut Session, from: usize, to: usize) -> Value {
    run(s, "select.range", json!({ "anchor": { "block": 0, "off": from }, "focus": { "block": 0, "off": to } }))
}

/// `text` with a comment on its characters `from..to`.
fn commented(text: &str, from: usize, to: usize) -> Session {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": text }));
    select(&mut s, from, to);
    run(&mut s, "comment.add", json!({ "body": "Check", "name": "Ann" }));
    s
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

/// What each comment is on.
fn quotes(s: &mut Session) -> Vec<String> {
    let listed = run(s, "comment.list", json!({}));
    let threads = listed.as_array().or_else(|| listed["threads"].as_array()).cloned().unwrap_or_default();
    threads.iter().map(|t| t["anchor"]["quote"].as_str().unwrap_or_default().to_owned()).collect()
}

/// The text in the content control `name`.
fn in_control(s: &mut Session, name: &str) -> String {
    let listed = run(s, "form.listFields", json!({}));
    let fields = listed.as_array().or_else(|| listed["fields"].as_array()).cloned().unwrap_or_default();
    let field = fields.iter().find(|f| f["name"] == name).unwrap_or_else(|| panic!("{listed}"));
    field["value"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn a_position_after_a_comment_is_the_one_read() {
    let mut s = commented("ABCDEFGHI", 0, 3);
    let answer = select(&mut s, 3, 6);
    assert_eq!(s.selected_text(), "DEF");
    assert_eq!((&answer["anchor"]["off"], &answer["focus"]["off"]), (&json!(3), &json!(6)), "{answer}");
    run(&mut s, "text.insert", json!({ "text": "XYZ" }));
    assert_eq!(text(&s), "ABCXYZGHI");
    assert_eq!(quotes(&mut s), ["ABC"], "the comment is on what it was on");
    // The answer of every command that gives a position goes back to it unchanged.
    let found = run(&mut s, "edit.find", json!({ "text": "GHI" }));
    let first = found["matches"][0].clone();
    assert_eq!((&first["start"]["off"], &first["end"]["off"]), (&json!(6), &json!(9)), "{found}");
    run(&mut s, "select.range", json!({ "anchor": first["start"], "focus": first["end"] }));
    assert_eq!(s.selected_text(), "GHI");
    let caret = run(&mut s, "caret.set", json!({ "pos": { "block": 0, "off": 9 } }));
    assert_eq!(caret["focus"]["off"], json!(9));
    let past = s.run("caret.set", &json!({ "pos": { "block": 0, "off": 10 } })).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(past.contains("9 characters long"), "{past}");
}

#[test]
fn reads_give_the_length_and_the_runs_positions_count() {
    let mut s = commented("ABCDEFGHI", 0, 3);
    select(&mut s, 3, 6);
    run(&mut s, "format.bold", json!({}));
    let block = run(&mut s, "file.inspect", json!({}))["blocks"][0].clone();
    assert_eq!((&block["len"], &block["text"], &block["objects"]), (&json!(9), &json!("ABCDEFGHI"), &Value::Null), "{block}");
    let bold: Vec<&Value> = block["runs"].as_array().into_iter().flatten().filter(|r| r["props"]["bold"] == true).collect();
    assert_eq!(bold.len(), 1, "{block}");
    assert_eq!((&bold[0]["start"], &bold[0]["end"]), (&json!(3), &json!(6)), "{block}");
}

#[test]
fn a_control_goes_around_the_text_at_the_positions_and_not_around_a_comments_end() {
    let mut s = commented("ABCDEFGHI", 0, 3);
    select(&mut s, 6, 9);
    run(&mut s, "form.addField", json!({ "kind": "text", "name": "last" }));
    assert_eq!(in_control(&mut s, "last"), "GHI");
    // Right after the comment, and on the commented text itself.
    select(&mut s, 3, 6);
    run(&mut s, "form.addField", json!({ "kind": "text", "name": "middle" }));
    assert_eq!(in_control(&mut s, "middle"), "DEF");
    run(&mut s, "form.fill", json!({ "values": { "middle": "xyz", "last": "9" } }));
    assert_eq!(text(&s), "ABCxyz9");
    assert_eq!(quotes(&mut s), ["ABC"]);
    let mut s = commented("ABCDEF", 3, 6);
    select(&mut s, 3, 6);
    run(&mut s, "form.addField", json!({ "kind": "text", "name": "on" }));
    run(&mut s, "form.fill", json!({ "values": { "on": "GHI" } }));
    assert_eq!(text(&s), "ABCGHI");
    assert_eq!(quotes(&mut s), ["GHI"], "the comment is on what takes the text's place");
}

#[test]
fn a_caret_beside_a_comment_types_beside_it() {
    let mut s = commented("ABCDEFGHI", 3, 6);
    run(&mut s, "caret.set", json!({ "pos": { "block": 0, "off": 6 } }));
    run(&mut s, "text.insert", json!({ "text": "2" }));
    run(&mut s, "caret.set", json!({ "pos": { "block": 0, "off": 3 } }));
    run(&mut s, "text.insert", json!({ "text": "1" }));
    assert_eq!(text(&s), "ABC1DEF2GHI");
    assert_eq!(quotes(&mut s), ["DEF"]);
    // In it, it is in the comment.
    run(&mut s, "caret.set", json!({ "pos": { "block": 0, "off": 5 } }));
    run(&mut s, "text.insert", json!({ "text": "-" }));
    assert_eq!(quotes(&mut s), ["D-EF"]);
}

#[test]
fn a_phrase_is_found_across_the_end_of_a_comment_or_a_bookmark() {
    let mut s = commented("ABCDEFGHI", 0, 3);
    select(&mut s, 5, 7);
    run(&mut s, "bookmark.insert", json!({ "name": "mark" }));
    run(&mut s, "select.text", json!({ "text": "BCD" }));
    assert_eq!(s.selected_text().replace('\u{FFFC}', ""), "BCD");
    let answer = run(&mut s, "select.text", json!({ "text": "DEF" }));
    assert_eq!(s.selected_text().replace('\u{FFFC}', ""), "DEF", "{answer}");
    for (options, count) in [(json!({ "text": "cdefg" }), 1), (json!({ "text": "B.*H", "regex": true }), 1), (json!({ "text": "HA" }), 0)] {
        let found = run(&mut s, "edit.find", options.clone());
        assert_eq!(found["count"], json!(count), "{options}: {found}");
    }
    // Replacing what crosses an end keeps the rest of the comment and of the bookmark.
    run(&mut s, "edit.replace", json!({ "text": "CDEF", "replacement": "-", "all": true, "matchCase": true }));
    assert_eq!(text(&s), "AB-GHI");
    let kept: Vec<bool> = s.doc.body[0]
        .as_para()
        .into_iter()
        .flat_map(|p| &p.objects)
        .filter_map(|o| match o {
            InlineObject::BookmarkStart { .. } => Some(true),
            InlineObject::BookmarkEnd { .. } => Some(false),
            _ => None,
        })
        .collect();
    assert_eq!(kept, [true, false], "both ends of the bookmark, in order");
    assert_eq!(quotes(&mut s).len(), 1);
}

/// A search still reads across no tracked deletion, and gives no place inside one.
#[test]
fn a_search_reads_no_deleted_text_beside_a_comment() {
    let mut s = commented("ABCDEFGHI", 0, 3);
    run(&mut s, "change.track", json!({ "value": true }));
    select(&mut s, 4, 6);
    run(&mut s, "text.delete", json!({}));
    for (what, count) in [("CD", 1), ("DGHI", 0), ("DE", 0), ("GHI", 1)] {
        assert_eq!(run(&mut s, "edit.find", json!({ "text": what }))["count"], json!(count), "{what}");
    }
}

#[test]
fn a_new_style_takes_the_formatting_and_not_the_control_it_is_made_in() {
    let mut s = Session::new(Document::new());
    run(&mut s, "text.insert", json!({ "text": "ABCDEF" }));
    select(&mut s, 0, 6);
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "form.addField", json!({ "kind": "text", "name": "field" }));
    select(&mut s, 2, 4);
    run(&mut s, "style.add", json!({ "name": "Mine" }));
    let mine = s.doc.styles.find("Mine").unwrap_or_else(|| panic!("the style"));
    assert_eq!(mine.chr.bold, Some(true));
    assert!(mine.chr.sdt.is_empty() && mine.chr.control.is_none(), "{:?}", mine.chr);
    let stored = serde_json::to_string(mine).unwrap_or_default();
    assert!(!stored.contains("contentControl") && !stored.contains("sdt"), "{stored}");
    // The same for a style made to match the text.
    select(&mut s, 2, 4);
    run(&mut s, "style.updateToMatch", json!({ "style": "Heading 1" }));
    let heading = s.doc.styles.find("Heading 1").unwrap_or_else(|| panic!("the style"));
    assert!(heading.chr.sdt.is_empty() && heading.chr.control.is_none(), "{:?}", heading.chr);
}

/// A rich text control around the commented paragraphs, filled: the comment is on what fills it.
#[test]
fn filling_a_control_keeps_the_comments_on_its_content() {
    for (paragraphs, fill, shown) in [(1, "GHI", "GHI"), (2, "GHI\nJKL", "GHI\nJKL"), (2, "one", "one")] {
        let mut s = Session::new(Document::new());
        run(&mut s, "text.insert", json!({ "text": "ABC" }));
        if paragraphs > 1 {
            run(&mut s, "text.newParagraph", json!({}));
            run(&mut s, "text.insert", json!({ "text": "DEF" }));
        }
        run(&mut s, "edit.selectAll", json!({}));
        run(&mut s, "comment.add", json!({ "body": "Check", "name": "Ann" }));
        run(&mut s, "edit.selectAll", json!({}));
        run(&mut s, "form.addField", json!({ "kind": "richText", "name": "body" }));
        run(&mut s, "form.fill", json!({ "values": { "body": fill } }));
        assert_eq!(text(&s), shown);
        assert_eq!(quotes(&mut s), [shown], "{paragraphs} paragraphs filled with {fill:?}");
    }
}

/// The whole of a comment's text copied is copied with the comment, and cut it moves with it; a
/// part of the text, or the text beside it, brings no comment.
#[test]
fn the_whole_text_of_a_comment_is_copied_with_it() {
    let pasted = |command: &str, from: usize, to: usize| {
        let mut s = commented("ABCDEFGHI", 3, 6);
        select(&mut s, from, to);
        run(&mut s, command, json!({}));
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "text.insert", json!({ "text": " " }));
        run(&mut s, "edit.paste", json!({}));
        // The session's comments: 0 is the one made here.
        (text(&s), quotes(&mut s), s.doc.comments.keys().copied().collect::<Vec<_>>())
    };
    assert_eq!(pasted("edit.copy", 3, 6), ("ABCDEFGHI DEF".into(), vec!["DEF".to_owned(), "DEF".to_owned()], vec![0, 1]));
    assert_eq!(pasted("edit.cut", 3, 6), ("ABCGHI DEF".into(), vec!["DEF".to_owned()], vec![0]), "the same comment, moved");
    for (from, to, copied) in [(3, 5, "DE"), (0, 3, "ABC"), (6, 9, "GHI"), (4, 8, "EFGH")] {
        let there = (format!("ABCDEFGHI {copied}"), vec!["DEF".to_owned()], vec![0]);
        assert_eq!(pasted("edit.copy", from, to), there, "{from}..{to}");
    }
}
