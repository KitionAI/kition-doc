//! An envelope, labels, merged letters and a blank page take the place of all a document holds. In a
//! document a host serves, whose file stays its own, each is an edit of whoever ran it: a step of theirs
//! to undo, something to save, and the steps of the other are still there. One process, one host
//! (`serve_hosted`), so these tests have a file of their own.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_engine::Origin;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kit::tools::{KitTools, ToolMods};
use serde_json::{Value, json};

const NAME: &str = "Letter.docx";
const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

fn person(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

fn agent(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute_as(command, params.clone(), &Origin::agent("agent:test")).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

/// The file of a letter with a header, a picture, a table, a merge field, a comment, a tracked change and
/// a style of its own.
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
    person(&mut doc, "select.text", json!({ "text": "truly" }));
    person(&mut doc, "format.bold", json!({}));
    person(&mut doc, "style.add", json!({ "name": "Closing words" }));
    person(&mut doc, "caret.docEnd", json!({}));
    person(&mut doc, "change.track", json!({ "value": true }));
    person(&mut doc, "text.insert", json!({ "text": ", Ann" }));
    person(&mut doc, "change.track", json!({ "value": false }));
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

/// That, and the comments, the tracked changes and the styles there are.
fn holds(doc: &mut DocDocument) -> Value {
    let beside = ["comment.list", "change.list", "style.list"].map(|list| person(doc, list, json!({})));
    json!({ "says": says(doc), "beside": beside })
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
        let was = holds(&mut doc);
        let [comments, changes, styles] = [0, 1, 2].map(|list| was["beside"][list].to_string());
        assert!(comments.contains("Warmer?") && changes.contains("Ann") && styles.contains("Closing words"), "{was}");
        person(&mut doc, "text.insert", json!({ "text": "My " }));
        saved(&mut doc);
        let typed = holds(&mut doc);

        agent(&mut doc, command, serde_json::from_str(params).unwrap());
        let made = holds(&mut doc);
        assert_ne!(made, typed, "{command}");
        assert!(doc.dirty(), "{command}: there is something to save");

        // The agent's step, and the person's under it, which is still theirs to undo.
        assert_eq!(agent(&mut doc, "edit.undo", json!({})).get("error"), None);
        assert_eq!(holds(&mut doc), typed, "{command}: undone");
        assert!(!doc.dirty(), "{command}: undone, it is what the file holds");
        agent(&mut doc, "edit.redo", json!({}));
        assert_eq!(holds(&mut doc), made, "{command}: redone");
        agent(&mut doc, "edit.undo", json!({}));
        person(&mut doc, "edit.undo", json!({}));
        assert_eq!(holds(&mut doc), was, "{command}: the person's step is undone too");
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
    let was = holds(&mut doc);
    person(&mut doc, "mailMerge.recipients", json!({ "rows": [{ "Name": "Ada" }, { "Name": "Ben" }] }));
    person(&mut doc, "mailMerge.finish", json!({}));
    assert!(says(&mut doc).to_string().contains("Dear Ben") && doc.dirty());
    person(&mut doc, "edit.undo", json!({}));
    assert_eq!(holds(&mut doc), was, "the letter with its field is back");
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

/// A document that says `lines`, numbered, and an empty line.
fn numbered(lines: &[&str]) -> DocDocument {
    kition_doc_kit::files::serve_hosted();
    let mut doc = DocDocument::create(NAME, 0, 0).unwrap();
    number(&mut doc, lines);
    doc
}

/// Writes `lines`, numbered, at the end of the document, whose last line is empty, and an empty line.
fn number(doc: &mut DocDocument, lines: &[&str]) {
    person(doc, "caret.docEnd", json!({}));
    for line in lines {
        person(doc, "text.insert", json!({ "text": line }));
        person(doc, "text.newParagraph", json!({}));
    }
    select(doc, lines[0], lines[lines.len() - 1], false);
    person(doc, "paragraph.numbering", json!({}));
}

/// Selects the lines from `first` to `last`, with the end of this one too where `whole`.
fn select(doc: &mut DocDocument, first: &str, last: &str, whole: bool) {
    let blocks = person(doc, "file.inspect", json!({}))["blocks"].clone();
    let at = |line: &str| blocks.as_array().unwrap().iter().position(|block| block["text"] == line).unwrap();
    let pos = |block: usize, off: usize| json!({ "story": "body", "path": [block], "off": off });
    let end = if whole { pos(at(last) + 1, 0) } else { pos(at(last), last.chars().count()) };
    person(doc, "select.range", json!({ "anchor": pos(at(first), 0), "focus": end }));
}

/// The lines of the body, each after the list it is in: `A` is the first list there is, `B` the next.
fn lines(doc: &mut DocDocument) -> Vec<String> {
    let blocks = person(doc, "file.inspect", json!({}))["blocks"].clone();
    let mut lists: Vec<Value> = Vec::new();
    let mut line = |block: &Value| {
        let (list, text) = (&block["list"]["list"], block["text"].as_str().unwrap_or_default());
        if list.is_null() {
            return text.to_owned();
        }
        if !lists.contains(list) {
            lists.push(list.clone());
        }
        let list = lists.iter().position(|own| own == list).unwrap();
        format!("{}. {text}", ["A", "B", "C"][list])
    };
    blocks.as_array().unwrap().iter().map(&mut line).filter(|line| !line.is_empty()).collect()
}

fn copy(doc: &mut DocDocument, line: &str) {
    select(doc, line, line, true);
    person(doc, "edit.copy", json!({}));
}

fn paste(doc: &mut DocDocument) {
    person(doc, "caret.docEnd", json!({}));
    person(doc, "edit.paste", json!({}));
}

fn undo_until(doc: &mut DocDocument, command: &str, was: &[String]) {
    for _ in 0..40 {
        if lines(doc) == was {
            return;
        }
        person(doc, command, json!({}));
    }
    panic!("{command} does not come to {was:?}: {:?}", lines(doc));
}

/// The letter that is back after an Undo is the document its list was copied in: what is pasted goes on
/// in that list. And the same of the envelope after a Redo.
#[test]
fn a_list_copied_before_an_undo_is_still_the_documents_own() {
    for (command, params) in MADE {
        let mut doc = numbered(&["Pay on time", "Return the keys"]);
        let letter = lines(&mut doc);
        assert_eq!(letter, ["A. Pay on time", "A. Return the keys"]);
        copy(&mut doc, "Return the keys");
        agent(&mut doc, command, serde_json::from_str(params).unwrap());
        agent(&mut doc, "edit.undo", json!({}));
        assert_eq!(lines(&mut doc), letter);
        paste(&mut doc);
        assert_eq!(lines(&mut doc), ["A. Pay on time", "A. Return the keys", "A. Return the keys"], "{command}: undone");
    }

    let mut doc = numbered(&["Pay on time"]);
    let letter = lines(&mut doc);
    person(&mut doc, "file.new", json!({}));
    number(&mut doc, &["Box of plates", "Box of cups"]);
    let made = lines(&mut doc);
    copy(&mut doc, "Box of cups");
    undo_until(&mut doc, "edit.undo", &letter);
    undo_until(&mut doc, "edit.redo", &made);
    paste(&mut doc);
    assert_eq!(lines(&mut doc), ["A. Box of plates", "A. Box of cups", "A. Box of cups"], "done again");
}

/// What was copied in another document brings its own list, also where that one was made of this one
/// and is undone, and another was made after it.
#[test]
fn a_list_copied_in_what_was_undone_is_not_the_letters() {
    let mut doc = numbered(&["Pay on time", "Return the keys"]);
    let letter = lines(&mut doc);
    person(&mut doc, "file.new", json!({}));
    number(&mut doc, &["Box of plates"]);
    copy(&mut doc, "Box of plates");
    undo_until(&mut doc, "edit.undo", &letter);
    paste(&mut doc);
    assert_eq!(lines(&mut doc), ["A. Pay on time", "A. Return the keys", "B. Box of plates"], "in the letter");
    undo_until(&mut doc, "edit.undo", &letter);

    person(&mut doc, "file.new", json!({}));
    number(&mut doc, &["Chairs", "Tables"]);
    paste(&mut doc);
    assert_eq!(lines(&mut doc), ["A. Chairs", "A. Tables", "B. Box of plates"], "in another one made of it");
}

/// A blank page in the place of what a document says is refused where an edit is: it could be saved
/// over the document.
#[test]
fn a_blank_page_does_not_replace_a_document_that_takes_no_edits() {
    let file = letter();
    let new = |doc: &mut DocDocument, key: bool| {
        if key {
            doc.key("n", ToolMods { command: true, ..ToolMods::default() }, 1.0).map(|_| ())
        } else {
            doc.execute("file.new", json!({})).map(|_| ())
        }
    };
    let locks: [(&str, &str); 6] = [
        ("readOnly", "protected (read only)"),
        ("forms", "restricted to filling in its fields"),
        ("comments", "only comments are allowed"),
        ("trackedChanges", "only tracked changes are allowed"),
        ("commenting", "open for commenting only"),
        ("reading", "Read Mode is on"),
    ];
    for (lock, why) in locks {
        let mut doc = DocDocument::open(NAME, &file).unwrap();
        match lock {
            "commenting" => doc.set_comment_only(true),
            "reading" => drop(person(&mut doc, "view.readMode", json!({}))),
            mode => drop(person(&mut doc, "file.restrictEditing", json!({ "mode": mode }))),
        }
        saved(&mut doc);
        let was = holds(&mut doc);
        let error = new(&mut doc, false).unwrap_err();
        assert!(error.contains("file.new") && error.contains(why), "{lock}: {error}");
        // The key does nothing in Read Mode, as the others that edit, and says so elsewhere.
        assert_eq!(new(&mut doc, true).is_ok(), lock == "reading", "{lock}");
        if lock != "reading" {
            let error = doc.execute_as("file.new", json!({}), &Origin::agent("agent:test")).unwrap_err();
            assert!(error.contains(why), "{lock}: {error}");
        }
        assert_eq!(holds(&mut doc), was, "{lock}");
        assert!(!doc.dirty(), "{lock}: there is nothing to save over the file");
        match lock {
            "commenting" => doc.set_comment_only(false),
            "reading" => drop(person(&mut doc, "view.printLayout", json!({}))),
            _ => drop(person(&mut doc, "file.restrictEditing", json!({ "mode": "none" }))),
        }
        new(&mut doc, true).unwrap();
        assert_eq!(lines(&mut doc), [""; 0], "{lock}: it is a blank page again once edits are taken");
    }
}
