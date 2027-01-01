//! An envelope, labels, merged letters and a blank page take the place of all a document holds. In a
//! document a host serves, whose file stays its own, each is an edit of whoever ran it: a step of theirs
//! to undo, something to save, and the steps of the other are still there. One process, one host
//! (`serve_hosted`), so these tests have a file of their own.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_engine::Origin;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const NAME: &str = "Letter.docx";
const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

fn person(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

fn agent(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute_as(command, params.clone(), &Origin::agent("agent:test")).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

/// The file of a letter with a header, a picture, a table, a merge field and a comment.
fn letter() -> Vec<u8> {
    kition_doc_kit::files::serve_hosted();
    let mut doc = DocDocument::create(NAME, 0, 0).unwrap();
    person(&mut doc, "text.insert", json!({ "text": "Dear " }));
    person(&mut doc, "mailMerge.insertField", json!({ "field": "Name" }));
    person(&mut doc, "text.newParagraph", json!({}));
    person(&mut doc, "image.insert", json!({ "data": DOT, "width": 40 }));
    person(&mut doc, "text.newParagraph", json!({}));
    person(&mut doc, "table.insert", json!({ "rows": 2, "columns": 2 }));
    person(&mut doc, "caret.docEnd", json!({}));
    person(&mut doc, "text.insert", json!({ "text": "Yours truly" }));
    person(&mut doc, "select.text", json!({ "text": "Yours" }));
    person(&mut doc, "comment.add", json!({ "body": "Warmer?" }));
    person(&mut doc, "header.insert", json!({ "text": "Harbour works" }));
    person(&mut doc, "header.close", json!({}));
    doc.save(Some(NAME)).unwrap()
}

fn saved(doc: &mut DocDocument) -> Vec<u8> {
    let bytes = doc.save(Some(NAME)).unwrap();
    doc.mark_saved();
    assert!(!doc.dirty(), "nothing is left to save");
    bytes
}

/// What the document says, in the body and beside it, and the size of its page.
fn says(doc: &mut DocDocument) -> Value {
    let read = person(doc, "file.inspect", json!({}));
    json!({ "blocks": read["blocks"], "parts": read["parts"], "page": read["sections"][0]["props"] })
}

const MADE: [(&str, &str); 3] = [
    ("mailMerge.envelopes", r#"{"delivery": "1 Quay Street", "return": "Harbour Office", "size": "envelope10"}"#),
    ("mailMerge.labels", r#"{"rows": 2, "columns": 2, "text": "Box 1"}"#),
    ("file.new", "{}"),
];

#[test]
fn an_agent_makes_an_envelope_of_a_letter_and_undoes_it() {
    let file = letter();
    for (command, params) in MADE {
        let mut doc = DocDocument::open(NAME, &file).unwrap();
        let was = says(&mut doc);
        person(&mut doc, "text.insert", json!({ "text": "My " }));
        saved(&mut doc);
        let typed = says(&mut doc);

        agent(&mut doc, command, serde_json::from_str(params).unwrap());
        let made = says(&mut doc);
        assert_ne!(made, typed, "{command}");
        assert!(doc.dirty(), "{command}: there is something to save");

        // The agent's step, and the person's under it, which is still theirs to undo.
        assert_eq!(agent(&mut doc, "edit.undo", json!({})).get("error"), None);
        assert_eq!(says(&mut doc), typed, "{command}: undone");
        assert!(!doc.dirty(), "{command}: undone, it is what the file holds");
        agent(&mut doc, "edit.redo", json!({}));
        assert_eq!(says(&mut doc), made, "{command}: redone");
        agent(&mut doc, "edit.undo", json!({}));
        person(&mut doc, "edit.undo", json!({}));
        assert_eq!(says(&mut doc), was, "{command}: the person's step is undone too");
    }
}

#[test]
fn what_an_agent_made_of_a_letter_is_in_its_file() {
    let file = letter();
    for (command, params) in MADE {
        let mut doc = DocDocument::open(NAME, &file).unwrap();
        agent(&mut doc, command, serde_json::from_str(params).unwrap());
        let made = says(&mut doc);
        let bytes = saved(&mut doc);
        let mut read = DocDocument::open(NAME, &bytes).unwrap();
        assert_eq!(says(&mut read), made, "{command}");
        assert_eq!(person(&mut read, "comment.list", json!({})), json!([]), "{command}: a comment on the letter is not on it");
        let first = read.inspect().unwrap()["blocks"][0]["id"].clone();
        // And goes on from there, saved once more.
        let place = if command == "mailMerge.labels" { doc.inspect().unwrap()["blocks"][1]["id"].clone() } else { first };
        agent(&mut doc, "paragraph.insert", json!({ "after": place, "text": "One more line" }));
        let bytes = saved(&mut doc);
        assert!(says(&mut DocDocument::open(NAME, &bytes).unwrap()).to_string().contains("One more line"), "{command}");
    }
}

#[test]
fn merged_letters_are_a_step_to_undo() {
    let mut doc = DocDocument::open(NAME, &letter()).unwrap();
    let was = says(&mut doc);
    person(&mut doc, "mailMerge.recipients", json!({ "rows": [{ "Name": "Ada" }, { "Name": "Ben" }] }));
    person(&mut doc, "mailMerge.finish", json!({}));
    assert!(says(&mut doc).to_string().contains("Dear Ben") && doc.dirty());
    person(&mut doc, "edit.undo", json!({}));
    assert_eq!(says(&mut doc), was, "the letter with its field is back");
}

#[test]
fn an_envelope_of_a_locked_letter_stays_locked() {
    let mut doc = DocDocument::open(NAME, &letter()).unwrap();
    person(&mut doc, "file.encrypt", json!({ "password": "quay" }));
    agent(&mut doc, "mailMerge.envelopes", json!({ "delivery": "1 Quay Street" }));
    assert!(doc.encrypted());
    let bytes = saved(&mut doc);
    assert!(DocDocument::file_encrypted(NAME, &bytes), "the file opens with the password alone, as the letter did");
}
