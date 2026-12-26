//! What a file of a document lacks: the pictures it shows and the package parts it keeps whose
//! bytes the engine was not given, by the page they are on, and nothing else.

use std::sync::Arc;

use kition_doc_engine::doc::{Document, Pos};
use kition_doc_engine::{MemoryBlobs, Selection, Session};
use serde_json::{Value, json};

/// One white pixel.
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4//8/AAX+Av4N70a4AAAAAElFTkSuQmCC";

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// A picture on the second page of a document that keeps a part of no bytes at all (a file may
/// hold one), opened elsewhere from its state: nobody has handed over the picture yet.
fn opened_elsewhere() -> Session {
    let mut doc = Document::from_text("First page");
    doc.passthrough.insert("word/customizations.xml".into(), Arc::default());
    let mut s = Session::new(doc);
    s.sel = Selection::caret(Pos::body(0, 10));
    run(&mut s, "text.pageBreak", json!({}));
    run(&mut s, "image.insert", json!({ "data": PIXEL }));
    let state = s.snapshot().unwrap();
    let mut other = Session::new(Document::new());
    other.open_snapshot(&state, MemoryBlobs::default()).unwrap();
    assert!(other.doc.passthrough.values().any(|bytes| bytes.is_empty()), "the empty part is kept");
    other
}

/// A part that holds nothing lacks nothing: it is not asked of the host, and no file is refused or
/// said to lack something for it.
#[test]
fn an_empty_part_is_not_a_missing_one() {
    let mut s = opened_elsewhere();
    assert_eq!(s.wanted_assets().len(), 1, "the picture alone is asked for: {:?}", s.wanted_assets());
    // The picture deleted, the document lacks nothing it shows.
    run(&mut s, "edit.selectAll", json!({}));
    run(&mut s, "text.delete", json!({}));
    s.has_its_pictures(true).unwrap();
}

#[test]
fn a_refused_copy_says_on_which_page_the_picture_is() {
    let mut s = opened_elsewhere();
    for parts in [true, false] {
        let refused = s.has_its_pictures(parts).unwrap_err().to_string();
        assert!(refused.contains("1 picture of this document, on page 2, could not be loaded"), "{refused}");
    }
}
