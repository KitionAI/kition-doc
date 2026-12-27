//! The person's undo steps as a host sees them: the value a dialog or a drag shows is taken back by its
//! step's number, a host's change is no step, and a document undone to its file has nothing to save.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_engine::Origin;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use kition_kit::testing::check_take_back;
use serde_json::{Value, json};

const NAME: &str = "Report.docx";

/// Two paragraphs in a file nothing was changed since.
fn document() -> DocDocument {
    let mut doc = DocDocument::create(NAME, 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "Sales rose." })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    doc.execute("text.insert", json!({ "text": "Costs fell." })).unwrap();
    DocDocument::open(NAME, &doc.save(None).unwrap()).unwrap()
}

fn insert(doc: &mut DocDocument, block: usize, text: &str, origin: &Origin) {
    let pos = json!({ "block": block, "off": 0 });
    doc.execute("select.range", json!({ "anchor": pos, "focus": pos })).unwrap();
    doc.execute_as("text.insert", json!({ "text": text }), origin).unwrap();
}

fn texts(doc: &mut DocDocument) -> [String; 2] {
    [0, 1].map(|block| doc.execute("file.paragraph", json!({ "path": [block] })).unwrap()["paragraph"]["text"].as_str().unwrap().to_owned())
}

#[test]
fn the_last_value_of_a_gesture_is_taken_back_alone() {
    let run = |doc: &mut DocDocument, command: &str, params: Value| doc.execute(command, params).map(|_| ());
    // The document has made no KDM state yet, and has made one.
    for made in [false, true] {
        let mut doc = document();
        if made {
            doc.version().unwrap();
            assert!(doc.has_kdm_state());
        }
        check_take_back(
            &mut doc,
            |doc| run(doc, "text.insert", json!({ "text": "Our own. " })),
            |doc| run(doc, "paragraph.align", json!({ "value": "right" })),
        )
        .unwrap_or_else(|error| panic!("KDM state {made}: {error}"));
    }
}

#[test]
fn a_hosts_change_stays_when_the_person_undoes_theirs() {
    let person = Origin::person("person:local");
    let mut doc = document();
    insert(&mut doc, 0, "Own. ", &person);
    let step = doc.undo_step();
    insert(&mut doc, 1, "Host. ", &Origin::system("host"));
    assert_eq!(doc.undo_step(), step);
    doc.execute("edit.undo", json!({})).unwrap();
    assert_eq!(texts(&mut doc), ["Sales rose.", "Host. Costs fell."]);
    assert!(doc.dirty(), "the host's change is in no file");
    doc.execute("edit.redo", json!({})).unwrap();
    assert_eq!(texts(&mut doc), ["Own. Sales rose.", "Host. Costs fell."]);
}

#[test]
fn a_document_undone_to_its_file_has_nothing_to_save() {
    let person = Origin::person("person:local");
    let mut doc = document();
    assert!(!doc.dirty());
    insert(&mut doc, 0, "Own. ", &person);
    assert!(doc.dirty());
    assert!(doc.take_back_step(doc.undo_step().unwrap()).unwrap());
    assert!(!doc.dirty());

    // A save on its way holds another text than the document undone since, until it is known to have failed.
    insert(&mut doc, 0, "Own. ", &person);
    doc.save(None).unwrap();
    doc.execute("edit.undo", json!({})).unwrap();
    assert!(doc.dirty());
    doc.save_dropped();
    assert!(!doc.dirty());
}
