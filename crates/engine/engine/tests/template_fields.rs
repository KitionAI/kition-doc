//! The named fields of a template are filled in by their names
//! (`doc.forms.fields/template-fields`): `form.listFields` lists them, `form.fill` writes each value in
//! its place in the formatting that is there, lines into a field of whole paragraphs as paragraphs,
//! a field emptied keeps its place, and the saved file still has every field's marks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;

use kition_doc_engine::Session;
use serde_json::{Value, json};

#[path = "../../../formats/docx/tests/sources/template_fields.rs"]
mod sources;

use sources::{body, document_xml, docx, end, field, outline, p, start};

fn run(s: &mut Session, id: &str, params: Value) -> Value {
    s.run(id, &params).unwrap_or_else(|e| panic!("{id} {params}: {e}"))
}

fn session(body: &str) -> Session {
    Session::new(kition_doc_docx::read(&docx(body)).unwrap())
}

fn saved(s: &Session) -> String {
    document_xml(&kition_doc_docx::write(&s.doc).unwrap())
}

fn values(s: &mut Session) -> Vec<(String, Value)> {
    let listed = run(s, "form.listFields", json!({}));
    listed["fields"].as_array().unwrap().iter().map(|f| (f["name"].as_str().unwrap().to_owned(), f["value"].clone())).collect()
}

#[test]
fn a_template_s_fields_are_listed_by_their_names() {
    let mut s = session(&body());
    let expected = [
        ("title", json!("Title here")),
        ("office", json!("Office")),
        ("year", json!("2000")),
        ("number", Value::Null),
        ("sender", json!("Sender")),
        ("cc", json!("Copy to")),
        ("body", json!("First.\nSecond.\nThird.")),
    ];
    assert_eq!(values(&mut s), expected.map(|(n, v)| (n.to_owned(), v)));
    let listed = run(&mut s, "form.listFields", json!({}));
    assert_eq!(listed["fields"][0]["kind"], "text");
    assert_eq!(listed["fields"][0]["readOnly"], false);
    assert_eq!(listed["fields"][4]["readOnly"], true);
}

#[test]
fn a_template_is_filled_in_by_name_and_keeps_its_fields() {
    let mut s = session(&body());
    let receipt = run(
        &mut s,
        "form.fill",
        json!({ "values": { "title": "On work", "office": "K", "year": "2026", "number": "7", "sender": "Me", "cc": "All", "body": "One.\nTwo.\nThree.\nFour." } }),
    );
    let entered: BTreeSet<&str> = receipt["entered"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect();
    assert_eq!(entered, BTreeSet::from(["title", "office", "year", "number", "cc", "body"]));
    assert_eq!(receipt["rejected"], json!([{ "name": "sender", "reason": "locked" }]));
    let filled = "<title>On work</title>|<office>K</office> [<year>2026</year>] <number>7</number>|<sender>Sender</sender>|<cc>All</cc>|<body>One.|Two.|Three.|Four.</body>|A mark <alone>alone.|";
    assert_eq!(outline(&saved(&s)), filled);
    // The number, empty before, has the formatting of the text beside it.
    let p = s.doc.body[1].as_para().unwrap();
    assert_eq!(p.props_of_char(p.len() - 1).size, Some(16.0));
    // One undo step.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(outline(&saved(&s)), outline(&document_xml(&docx(&body()))));
}

/// A bookmark at the start of a field's text, as the last place edited is marked with one, has no
/// formatting: what is written in the field has its text's.
#[test]
fn a_field_that_starts_with_a_bookmark_is_filled_in_its_text_s_formatting() {
    let bookmark = r#"<w:bookmarkStart w:id="0" w:name="_GoBack"/><w:bookmarkEnd w:id="0"/>"#;
    let whole = p(&field(0, "office", &[bookmark, &sources::run("Office")].concat()));
    let in_line = p(&[sources::run("No. "), field(1, "number", &[bookmark, &sources::run("0")].concat())].concat()).replace("_GoBack", "n");
    let lines = p(&field(2, "body", &[bookmark, &sources::run("Text")].concat())).replace("_GoBack", "b");
    let mut s = session(&[whole, in_line, lines].concat());
    run(&mut s, "form.fill", json!({ "values": { "office": "Centre", "number": "12", "body": "One.\nTwo." } }));
    assert_eq!(outline(&saved(&s)), "<office>Centre</office>|No. <number>12</number>|<body>One.|Two.</body>|");
    for (i, block) in s.doc.body.iter().enumerate().take(4) {
        let p = block.as_para().unwrap();
        for (range, props) in p.run_ranges() {
            assert_eq!(props.size, Some(16.0), "paragraph {i}, {:?}", &p.text[range]);
        }
    }
}

#[test]
fn a_field_emptied_keeps_its_place_and_shows_nothing() {
    let mut s = session(&body());
    run(&mut s, "form.fill", json!({ "values": { "title": "", "year": "", "body": "" } }));
    let emptied = "<title></title>|<office>Office</office> [<year></year>] <number></number>|";
    assert!(outline(&saved(&s)).starts_with(emptied), "{}", outline(&saved(&s)));
    assert!(!run(&mut s, "file.text", json!({}))["text"].as_str().unwrap().contains("Enter text here"));
    assert_eq!(values(&mut s).iter().filter(|(_, v)| v.is_null()).count(), 4);
    // Read again and filled again.
    let mut s = Session::new(kition_doc_docx::read(&kition_doc_docx::write(&s.doc).unwrap()).unwrap());
    run(&mut s, "form.fill", json!({ "values": { "title": "Back", "year": "2027", "body": "Text" } }));
    let filled = "<title>Back</title>|<office>Office</office> [<year>2027</year>] <number></number>|";
    assert!(outline(&saved(&s)).starts_with(filled), "{}", outline(&saved(&s)));
    assert!(outline(&saved(&s)).contains("<body>Text</body>|"));
    run(&mut s, "form.reset", json!({ "fields": ["title"] }));
    assert_eq!(values(&mut s)[0], ("title".to_owned(), Value::Null));
}

#[test]
fn lines_into_a_whole_paragraph_s_field_are_paragraphs() {
    let line = |t: &str| format!(r#"<w:p><w:pPr><w:ind w:firstLine="640"/></w:pPr>{}</w:p>"#, field(0, "body", &sources::run(t)));
    let mut s = session(&line("Text"));
    run(&mut s, "form.fill", json!({ "values": { "body": "One.\nTwo." } }));
    assert_eq!(outline(&saved(&s)), "<body>One.|Two.</body>|");
    for (i, block) in s.doc.body.iter().enumerate().take(2) {
        let p = block.as_para().unwrap();
        assert_eq!((p.props.indent_first, p.props_of_char(0).size), (Some(32.0), Some(16.0)), "paragraph {i}");
    }
    // Beside other text it stays in its line.
    let mut s = session(&p(&[sources::run("To "), field(0, "to", &sources::run("x"))].concat()));
    run(&mut s, "form.fill", json!({ "values": { "to": "A\nB" } }));
    assert_eq!(s.doc.body.len(), 1);
}

#[test]
fn a_template_s_field_is_renamed_and_taken_away() {
    let mut s = session(&body());
    run(&mut s, "form.setProps", json!({ "field": "title", "name": "heading", "readOnly": true }));
    assert!(saved(&s).contains(&start(0, "heading").replace(r#"readonly="0""#, r#"readonly="1""#)));
    let refused = s.run("form.setProps", &json!({ "field": "office", "label": "Office" })).unwrap_err().to_string();
    assert!(refused.contains("only `name` and `readOnly`"), "{refused}");
    run(&mut s, "form.removeField", json!({ "field": "heading" }));
    run(&mut s, "form.deleteField", json!({ "field": "body" }));
    let out = outline(&saved(&s));
    assert!(out.starts_with("Title here|<office>"), "{out}");
    assert!(!out.contains("body") && !out.contains("First."), "{out}");
    // The numbers go on from what is there.
    assert!(saved(&s).contains(&end(0)));
}
