//! Quick Parts and AutoText are the document's: what is saved from the selection is in its file, as
//! .docx and as .kdoc, and is listed, put in and deleted after the file is opened again.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::{Cursor, Read, Write};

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

/// The .docx `file` with what `change` makes of the text of each of its parts, by name, and the parts `more`.
fn rewritten(file: &[u8], change: impl Fn(&str, String) -> String, more: &[(&str, &str)]) -> Vec<u8> {
    let mut package = zip::ZipArchive::new(Cursor::new(file)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut put = |name: &str, bytes: &[u8]| {
        out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        out.write_all(bytes).unwrap();
    };
    for i in 0..package.len() {
        let mut part = package.by_index(i).unwrap();
        let (name, mut bytes) = (part.name().to_owned(), Vec::new());
        part.read_to_end(&mut bytes).unwrap();
        match String::from_utf8(bytes) {
            Ok(text) => put(&name, change(&name, text).as_bytes()),
            Err(other) => put(&name, other.as_bytes()),
        }
    }
    more.iter().for_each(|(name, text)| put(name, text.as_bytes()));
    out.finish().unwrap().into_inner()
}

/// What a paragraph is, its own id, its list's and its picture's key apart: of its list, the level.
fn paragraph(doc: &mut DocDocument, block: usize) -> Value {
    let mut read = run(doc, "file.paragraph", json!({ "path": [block] }));
    let list = run(doc, "file.inspect", json!({}))["blocks"][block]["list"]["level"].clone();
    for object in read["paragraph"]["objects"].as_array_mut().into_iter().flatten() {
        for own in ["media", "id", "uid"] {
            object.as_object_mut().unwrap().remove(own);
        }
    }
    json!({ "text": read["paragraph"]["text"], "runs": read["paragraph"]["runs"], "objects": read["paragraph"]["objects"], "style": read["paragraph"]["props"]["style"], "resolved": read["resolved"]["align"], "list": list })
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
        assert_eq!([&wanted[0]["list"], &wanted[1]["list"], &wanted[2]["list"]], [&json!(null), &json!(0), &json!(0)]);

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
        assert!(error.contains("Open the document in the editor, or work in a Word document (.docx)"), "{error}");
    }
    for reference in again.wanted_assets() {
        again.add_asset(&reference, &doc.asset_bytes(&reference)).unwrap();
    }
    assert_eq!(run(&mut again, "quickPart.insert", json!({ "save": "New" })), json!({ "parts": ["New", "Pay"] }));
}

/// The list of the parts is here and the glossary is only named, as in a file that carries the one and
/// not the other: it is said to be elsewhere, not damaged.
#[test]
fn a_glossary_that_has_not_arrived_is_not_a_damaged_one() {
    let mut doc = letter(NAMES[1]);
    select(&mut doc, (1, 0), (1, 3));
    run(&mut doc, "quickPart.insert", json!({ "save": "Pay" }));
    let bytes = doc.save(Some(NAMES[1])).unwrap();
    let mut again = DocDocument::open(NAMES[1], &bytes).unwrap();
    let is_glossary = |reference: &String| String::from_utf8_lossy(&doc.asset_bytes(reference)).contains("<w:glossaryDocument");
    let (glossary, others): (Vec<String>, Vec<String>) = again.wanted_assets().into_iter().partition(is_glossary);
    assert!(glossary.len() == 1 && !others.is_empty(), "{glossary:?} {others:?}");
    for reference in &others {
        again.add_asset(reference, &doc.asset_bytes(reference)).unwrap();
    }
    select(&mut again, (1, 0), (1, 6));
    for params in [json!({}), json!({ "save": "New" }), json!({ "insert": "Pay" }), json!({ "delete": "Pay" })] {
        let error = refused(&mut again, "quickPart.insert", params);
        assert!(error.contains("are not loaded here") && !error.contains("damaged"), "{error}");
    }
    again.add_asset(&glossary[0], &doc.asset_bytes(&glossary[0])).unwrap();
    assert_eq!(run(&mut again, "quickPart.insert", json!({ "save": "New" })), json!({ "parts": ["New", "Pay"] }));
}

fn shared(places: &[(&str, &str)]) -> Value {
    places.iter().map(|(gallery, category)| json!({ "name": "Signature", "gallery": gallery, "category": category })).collect()
}

/// The text of the paragraph a part is put in as, at the empty line.
fn put_in(doc: &mut DocDocument, params: Value) -> Value {
    run(doc, "caret.set", json!({ "pos": at(4, 0) }));
    run(doc, "quickPart.insert", params);
    let text = run(doc, "file.paragraph", json!({ "path": [4] }))["paragraph"]["text"].clone();
    run(doc, "edit.undo", json!({}));
    text
}

/// A Quick Part and an AutoText entry of one name are two: saving either replaces that one and says
/// so, and which one a call means is asked where its name does not say it.
#[test]
fn a_quick_part_and_an_autotext_entry_of_one_name_are_two() {
    for name in NAMES {
        let mut doc = letter(name);
        select(&mut doc, (1, 0), (1, 3));
        assert_eq!(run(&mut doc, "autoText.insert", json!({ "save": "Signature" })), json!({ "parts": ["Signature"] }));
        select(&mut doc, (2, 0), (2, 6));
        let both = shared(&[("quickParts", "General"), ("autoText", "General")]);
        let answer = run(&mut doc, "quickPart.insert", json!({ "save": "Signature" }));
        assert_eq!(answer, json!({ "parts": ["Signature"], "sharedNames": both }), "{name}: nothing is replaced");

        let mut doc = reopened(&mut doc, name);
        for command in ["insert", "delete"] {
            run(&mut doc, "caret.set", json!({ "pos": at(4, 0) }));
            let error = refused(&mut doc, "quickPart.insert", json!({ command: "Signature" }));
            assert!(error.contains("2 saved parts are called `Signature`") && error.contains("add the `gallery`"), "{error}");
            assert!(error.contains(r#""gallery":"quickParts""#) && error.contains(r#""gallery":"autoText""#), "{error}");
        }
        assert_eq!(put_in(&mut doc, json!({ "insert": "Signature", "gallery": "autoText" })), "Pay", "{name}");
        assert_eq!(put_in(&mut doc, json!({ "insert": "Signature", "gallery": "quickParts" })), "Return", "{name}");

        select(&mut doc, (3, 0), (3, 6));
        let answer = run(&mut doc, "quickPart.insert", json!({ "save": "Signature" }));
        assert_eq!(answer, json!({ "parts": ["Signature"], "sharedNames": both, "replaced": 1 }), "{name}");
        assert_eq!(put_in(&mut doc, json!({ "insert": "Signature", "gallery": "autoText" })), "Pay", "{name}: the other stays");
        assert_eq!(put_in(&mut doc, json!({ "insert": "Signature", "gallery": "quickParts" })), "Signed", "{name}");

        let answer = run(&mut doc, "quickPart.insert", json!({ "delete": "Signature", "gallery": "quickParts" }));
        assert_eq!(answer, json!({ "parts": ["Signature"] }), "{name}");
        assert_eq!(put_in(&mut doc, json!({ "insert": "Signature" })), "Pay", "{name}: the name alone says which");
    }
}

/// Two Quick Parts of one name, the one in a category another program made.
#[test]
fn quick_parts_of_one_name_in_two_categories_are_two() {
    let mut doc = letter(NAMES[0]);
    select(&mut doc, (1, 0), (1, 3));
    run(&mut doc, "quickPart.insert", json!({ "save": "Signature" }));
    let moved = |name: &str, text: String| {
        if name != "word/glossary/document.xml" {
            return text;
        }
        assert!(text.contains(r#"<w:name w:val="General"/>"#), "{text}");
        text.replace(r#"<w:name w:val="General"/>"#, r#"<w:name w:val="Letters &amp; notes"/>"#)
    };
    let file = rewritten(&doc.save(Some(NAMES[0])).unwrap(), moved, &[]);
    let mut doc = DocDocument::open(NAMES[0], &file).unwrap();
    select(&mut doc, (2, 0), (2, 6));
    let answer = run(&mut doc, "quickPart.insert", json!({ "save": "Signature" }));
    let both = shared(&[("quickParts", "General"), ("quickParts", "Letters & notes")]);
    assert_eq!(answer, json!({ "parts": ["Signature"], "sharedNames": both }), "that of the other category stays");

    let mut doc = reopened(&mut doc, NAMES[0]);
    let error = refused(&mut doc, "quickPart.insert", json!({ "insert": "Signature", "gallery": "quickParts" }));
    assert!(error.contains("2 saved parts are called") && error.contains("Letters & notes") && error.contains("the `category`"), "{error}");
    assert_eq!(put_in(&mut doc, json!({ "insert": "Signature", "category": "Letters & notes" })), "Pay");
    assert_eq!(put_in(&mut doc, json!({ "insert": "Signature", "category": "General" })), "Return");
    let answer = run(&mut doc, "quickPart.insert", json!({ "delete": "Signature", "category": "General" }));
    assert_eq!(answer, json!({ "parts": ["Signature"] }));
    assert_eq!(put_in(&mut doc, json!({ "insert": "Signature" })), "Pay");
}

/// `gallery` and `category` tell a saved part from the others: with nothing to put in or to delete, or
/// with a value no part has, the call does nothing and says so.
#[test]
fn a_gallery_or_a_category_that_says_nothing_is_refused() {
    let mut doc = letter(NAMES[0]);
    select(&mut doc, (1, 0), (1, 3));
    run(&mut doc, "quickPart.insert", json!({ "save": "Pay" }));
    for (params, why) in [
        (json!({ "gallery": "autoText" }), "which part to `insert` or to `delete`"),
        (json!({ "save": "New", "gallery": "autoText" }), "as AutoText by autoText.insert"),
        (json!({ "save": "New", "category": "Letters" }), "which part to `insert` or to `delete`"),
        (json!({ "insert": "Pay", "gallery": "docParts" }), "`gallery` is `quickParts`, `autoText`, `customQuickParts` or `customAutoText`"),
        (json!({ "insert": "Pay", "gallery": "autoText" }), "no saved part called `Pay` is there"),
        (json!({ "delete": "Pay", "category": "Letters" }), r#""category":"General""#),
    ] {
        let error = refused(&mut doc, "quickPart.insert", params);
        assert!(error.contains(why), "{error}");
    }
    assert_eq!(parts(&mut doc), json!(["Pay"]));
}

/// The header of a section is a part of the document an entry cannot hold.
#[test]
fn a_section_break_with_its_header_is_no_saved_part() {
    let mut doc = letter(NAMES[0]);
    run(&mut doc, "header.insert", json!({ "text": "Harbour works" }));
    run(&mut doc, "header.close", json!({}));
    run(&mut doc, "caret.set", json!({ "pos": at(2, 15) }));
    run(&mut doc, "page.break", json!({ "kind": "nextPage" }));
    let inspected = run(&mut doc, "file.inspect", json!({}));
    assert_eq!(inspected["sections"].as_array().unwrap().len(), 2, "{}", inspected["sections"]);
    select(&mut doc, (1, 0), (4, 3));
    for command in ["quickPart.insert", "autoText.insert"] {
        let error = refused(&mut doc, command, json!({ "save": "Terms" }));
        assert!(error.contains("a section break with its header or footer"), "{error}");
    }
    assert_eq!(parts(&mut doc), json!([]));
}

/// A .kdoc says what the parts are that it keeps, also where their bytes are not: without a glossary
/// among them there is no saved part, and none is saved in the place of what is not here.
#[test]
fn a_document_that_keeps_other_parts_has_no_saved_ones() {
    const ITEM: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml";
    let file = letter(NAMES[0]).save(Some(NAMES[0])).unwrap();
    let related = |name: &str, text: String| match name {
        "word/_rels/document.xml.rels" => text
            .replace("</Relationships>", &format!(r#"<Relationship Id="rIdItem" Type="{ITEM}" Target="../customXml/item1.xml"/></Relationships>"#)),
        _ => text,
    };
    let file = rewritten(&file, related, &[("customXml/item1.xml", "<case xmlns=\"urn:example:case\">7</case>")]);
    let doc = DocDocument::open(NAMES[0], &file).unwrap();
    let bytes = doc.save(Some(NAMES[1])).unwrap();
    let mut again = DocDocument::open(NAMES[1], &bytes).unwrap();
    assert!(!again.wanted_assets().is_empty(), "the kept part is not here");
    assert_eq!(run(&mut again, "quickPart.insert", json!({})), json!({ "parts": [] }));
    let error = refused(&mut again, "quickPart.insert", json!({ "insert": "Pay" }));
    assert!(error.contains("no saved part is called `Pay`; the document has none"), "{error}");
    select(&mut again, (1, 0), (1, 3));
    let error = refused(&mut again, "quickPart.insert", json!({ "save": "Pay" }));
    assert!(error.contains("are not loaded here") && error.contains("Open the document in the editor"), "{error}");
}
