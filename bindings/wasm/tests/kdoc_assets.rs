//! What a `.kdoc` names where no host keeps it: the file carries the bytes itself (`assets/<sha256>`,
//! kition-base's asset standard K3). A document served for agents has no such host, and one process
//! serves for good (`serve_hosted`), so this test has a file of its own. With the editor, see
//! `file_formats.rs`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

fn run(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

fn at(off: usize) -> Value {
    json!({ "story": "body", "path": [0], "off": off })
}

#[test]
fn a_word_document_saved_as_a_kdoc_keeps_its_pictures_and_saved_parts() {
    kition_doc_kit::files::serve_hosted();
    let mut word = DocDocument::create("Letter.docx", 0, 0).unwrap();
    run(&mut word, "text.insert", json!({ "text": "Signed here " }));
    run(&mut word, "image.insert", json!({ "data": DOT, "width": 40 }));
    run(&mut word, "select.range", json!({ "anchor": at(0), "focus": at(6) }));
    run(&mut word, "quickPart.insert", json!({ "save": "closing" }));
    let word = word.save(Some("Letter.docx")).unwrap();

    let opened = DocDocument::open("Letter.docx", &word).unwrap();
    let parts = opened.assets().as_array().unwrap().len();
    assert!(parts > 1, "a picture and a kept part");
    let first = opened.save(Some("Letter.kdoc")).unwrap();
    let mut kdoc = DocDocument::open("Letter.kdoc", &first).unwrap();
    assert_eq!(kdoc.wanted_assets(), Vec::<String>::new(), "the file brings them all");
    assert_eq!(kdoc.assets(), opened.assets());
    assert!(kdoc.summary().ends_with("words"), "{}", kdoc.summary());
    assert_eq!(kdoc.save(Some("Letter.kdoc")).unwrap(), first, "the same document, the same bytes");

    // Used and saved again, and made into a new document.
    assert_eq!(run(&mut kdoc, "quickPart.insert", json!({}))["parts"], json!(["closing"]));
    run(&mut kdoc, "caret.set", json!({ "pos": at(0) }));
    run(&mut kdoc, "quickPart.insert", json!({ "insert": "closing" }));
    let again = kdoc.save(Some("Letter.kdoc")).unwrap();
    let forked = DocDocument::fork_file(&again, "kdoc").unwrap();
    let ask = kition_kit::template::InstantiateFormatParams { now: "2027-01-01T00:00:00Z".into(), ..Default::default() };
    let made = DocDocument::instantiate_format(&again, "kdoc", &ask).unwrap().bytes;
    for file in [again, forked, made] {
        let mut doc = DocDocument::open("Letter.kdoc", &file).unwrap();
        assert_eq!(doc.wanted_assets(), Vec::<String>::new());
        assert!(run(&mut doc, "file.inspect", json!({})).to_string().contains("SignedSigned here"));
        assert_eq!(run(&mut doc, "quickPart.insert", json!({}))["parts"], json!(["closing"]));
        let word = doc.save(Some("Copy.docx")).unwrap();
        assert_eq!(DocDocument::open("Copy.docx", &word).unwrap().assets().as_array().unwrap().len(), parts);
    }
}
