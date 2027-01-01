//! Quick Parts and AutoText are the document's: what is saved from the selection is in its file, as
//! .docx and as .kdoc, and is listed, put in and deleted after the file is opened again.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const NAMES: [&str; 2] = ["Letter.docx", "Letter.kdoc"];
const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

fn run(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

fn refused(doc: &mut DocDocument, command: &str, params: Value) -> String {
    doc.execute(command, params.clone()).err().unwrap_or_else(|| panic!("{command} {params} ran"))
}

fn at(block: usize, off: usize) -> Value {
    json!({ "story": "body", "path": [block], "off": off })
}

fn select(doc: &mut DocDocument, from: (usize, usize), to: (usize, usize)) {
    run(doc, "select.range", json!({ "anchor": at(from.0, from.1), "focus": at(to.0, to.1) }));
}

/// A letter: a heading, two lettered lines, a bold word with a picture after it, and a last line.
fn letter(name: &str) -> DocDocument {
    let mut doc = DocDocument::create(name, 0, 0).unwrap();
    for text in ["Terms", "Pay on time", "Return the keys", "Signed here", ""] {
        run(&mut doc, "text.insert", json!({ "text": text }));
        run(&mut doc, "text.newParagraph", json!({}));
    }
    run(&mut doc, "text.insert", json!({ "text": "Last line" }));
    select(&mut doc, (0, 0), (0, 5));
    run(&mut doc, "paragraph.heading2", json!({}));
    select(&mut doc, (1, 0), (2, 15));
    run(&mut doc, "paragraph.numbering", json!({}));
    select(&mut doc, (3, 7), (3, 11));
    run(&mut doc, "format.bold", json!({}));
    run(&mut doc, "caret.set", json!({ "pos": at(3, 11) }));
    run(&mut doc, "image.insert", json!({ "data": DOT, "width": 40 }));
    doc
}

/// Saved and opened again. A .kdoc names the parts, whose bytes are the host's to keep and to give back.
fn reopened(doc: &mut DocDocument, name: &str) -> DocDocument {
    let bytes = doc.save(Some(name)).unwrap();
    let mut again = DocDocument::open(name, &bytes).unwrap();
    for reference in again.wanted_assets() {
        again.add_asset(&reference, &doc.asset_bytes(&reference)).unwrap();
    }
    again
}

/// What a paragraph is, its own id, its list's and its picture's key apart.
fn paragraph(doc: &mut DocDocument, block: usize) -> Value {
    let mut read = run(doc, "file.paragraph", json!({ "path": [block] }));
    let label = run(doc, "file.inspect", json!({}))["blocks"][block]["label"].clone();
    for object in read["paragraph"]["objects"].as_array_mut().into_iter().flatten() {
        for own in ["media", "id", "uid"] {
            object.as_object_mut().unwrap().remove(own);
        }
    }
    json!({ "text": read["paragraph"]["text"], "runs": read["paragraph"]["runs"], "objects": read["paragraph"]["objects"], "style": read["paragraph"]["props"]["style"], "resolved": read["resolved"]["align"], "label": label })
}

fn parts(doc: &mut DocDocument) -> Value {
    run(doc, "quickPart.insert", json!({}))["parts"].clone()
}

#[test]
fn saved_parts_are_in_the_file_and_used_after_it_is_opened_again() {
    for name in NAMES {
        let mut doc = letter(name);
        // The picture is one character.
        select(&mut doc, (0, 0), (3, 12));
        assert_eq!(run(&mut doc, "quickPart.insert", json!({ "save": "Terms" })), json!({ "parts": ["Terms"] }));
        select(&mut doc, (5, 0), (5, 9));
        assert_eq!(run(&mut doc, "autoText.insert", json!({ "save": "closing" })), json!({ "parts": ["Terms", "closing"] }), "{name}");
        let wanted: Vec<Value> = (0..4).map(|block| paragraph(&mut doc, block)).collect();

        let mut doc = reopened(&mut doc, name);
        let unsaved = doc.dirty();
        assert_eq!(parts(&mut doc), json!(["Terms", "closing"]), "{name}");
        assert_eq!(doc.dirty(), unsaved, "{name}: listing them changes nothing");
        assert!(!run(&mut doc, "file.inspect", json!({}))["canUndo"].as_bool().unwrap(), "{name}");

        run(&mut doc, "caret.set", json!({ "pos": at(4, 0) }));
        run(&mut doc, "quickPart.insert", json!({ "insert": "Terms" }));
        let put_in: Vec<Value> = (4..8).map(|block| paragraph(&mut doc, block)).collect();
        assert_eq!(put_in, wanted, "{name}");
        run(&mut doc, "caret.docEnd", json!({}));
        run(&mut doc, "autoText.insert", json!({ "insert": "closing" }));

        // And once more, with what was put in and without the part that was deleted.
        assert_eq!(run(&mut doc, "quickPart.insert", json!({ "delete": "Terms" })), json!({ "parts": ["closing"] }), "{name}");
        let mut doc = reopened(&mut doc, name);
        assert_eq!(parts(&mut doc), json!(["closing"]), "{name}");
        let kept: Vec<Value> = (4..8).map(|block| paragraph(&mut doc, block)).collect();
        assert_eq!(kept, wanted, "{name}");
        let last = run(&mut doc, "file.inspect", json!({}))["blocks"].as_array().unwrap().len() - 1;
        assert_eq!(paragraph(&mut doc, last)["text"], "Last lineLast line", "{name}");
    }
}

#[test]
fn saving_and_deleting_a_part_are_steps_to_undo() {
    for name in NAMES {
        let mut doc = letter(name);
        select(&mut doc, (1, 0), (1, 3));
        run(&mut doc, "quickPart.insert", json!({ "save": "Pay" }));
        doc.save(Some(name)).unwrap();
        doc.mark_saved();
        run(&mut doc, "quickPart.insert", json!({ "delete": "Pay" }));
        assert!(doc.dirty(), "{name}: there is something to save");
        run(&mut doc, "edit.undo", json!({}));
        assert_eq!(parts(&mut doc), json!(["Pay"]), "{name}");
        run(&mut doc, "edit.undo", json!({}));
        assert_eq!(parts(&mut doc), json!([]), "{name}");
        run(&mut doc, "edit.redo", json!({}));
        let mut doc = reopened(&mut doc, name);
        assert_eq!(parts(&mut doc), json!(["Pay"]), "{name}");
    }
}

#[test]
fn a_part_that_cannot_be_kept_or_is_not_there_is_refused() {
    let mut doc = letter(NAMES[0]);
    select(&mut doc, (1, 0), (1, 3));
    run(&mut doc, "quickPart.insert", json!({ "save": "Pay" }));
    run(&mut doc, "caret.set", json!({ "pos": at(2, 6) }));
    run(&mut doc, "footnote.insert", json!({ "text": "At the office" }));
    run(&mut doc, "select.text", json!({ "text": "Last" }));
    run(&mut doc, "comment.add", json!({ "body": "Really?" }));
    for (selection, why) in [("footnote", "a footnote"), ("comment", "a comment"), ("nothing", "nothing is selected")] {
        match selection {
            "footnote" => select(&mut doc, (2, 0), (3, 2)),
            "comment" => select(&mut doc, (4, 0), (5, 9)),
            _ => select(&mut doc, (3, 2), (3, 2)),
        }
        for command in ["quickPart.insert", "autoText.insert"] {
            let error = refused(&mut doc, command, json!({ "save": "New" }));
            assert!(error.contains(why) && error.contains(command), "{error}");
        }
    }
    for params in [json!({ "insert": "Paid" }), json!({ "delete": "Paid" })] {
        let error = refused(&mut doc, "quickPart.insert", params);
        assert!(error.contains("no saved part is called `Paid`") && error.contains("has `Pay`"), "{error}");
    }
    assert_eq!(parts(&mut doc), json!(["Pay"]));
}

/// While the host has not given the parts yet, which ones there are is not known: nothing is listed as
/// if there were none, and none is saved in the place of those.
#[test]
fn parts_that_have_not_arrived_are_not_taken_for_none() {
    let mut doc = letter(NAMES[1]);
    select(&mut doc, (1, 0), (1, 3));
    run(&mut doc, "quickPart.insert", json!({ "save": "Pay" }));
    let bytes = doc.save(Some(NAMES[1])).unwrap();
    let mut again = DocDocument::open(NAMES[1], &bytes).unwrap();
    select(&mut again, (1, 0), (1, 6));
    for params in [json!({}), json!({ "save": "New" }), json!({ "insert": "Pay" }), json!({ "delete": "Pay" })] {
        let error = refused(&mut again, "quickPart.insert", params);
        assert!(error.contains("are not loaded here"), "{error}");
    }
    for reference in again.wanted_assets() {
        again.add_asset(&reference, &doc.asset_bytes(&reference)).unwrap();
    }
    assert_eq!(run(&mut again, "quickPart.insert", json!({ "save": "New" })), json!({ "parts": ["New", "Pay"] }));
}
