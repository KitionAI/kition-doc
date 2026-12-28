//! The headings the editor's navigation pane lists (`DocDocument::headings`).

use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn run(doc: &mut DocDocument, command: &str, params: Value) {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
}

/// A document of `paragraphs`, each a style and a text.
fn written(paragraphs: &[(&str, &str)]) -> DocDocument {
    let mut doc = DocDocument::create("Untitled.kdoc", 0, 0).unwrap();
    for (index, (style, text)) in paragraphs.iter().enumerate() {
        if index > 0 {
            run(&mut doc, "text.newParagraph", json!({}));
        }
        run(&mut doc, "style.apply", json!({ "style": style }));
        if !text.is_empty() {
            run(&mut doc, "text.insert", json!({ "text": text }));
        }
    }
    doc
}

fn caret(doc: &mut DocDocument, block: usize) {
    run(doc, "caret.set", json!({ "pos": { "story": "body", "path": [block], "off": 0 } }));
}

#[test]
fn the_headings_come_in_order_with_the_one_the_caret_is_under() {
    let mut doc = written(&[("Normal", "Preface"), ("Heading 1", "Scope"), ("Normal", "Text"), ("Heading 3", "Deep"), ("Heading 1", "")]);
    let heading = |block: usize, level: u8, text: &str| json!({ "block": block, "level": level, "text": text, "number": null });
    let listed = json!([heading(1, 1, "Scope"), heading(3, 3, "Deep")]);
    for (block, current) in [(0, Value::Null), (1, json!(0)), (2, json!(0)), (3, json!(1)), (4, json!(1))] {
        caret(&mut doc, block);
        assert_eq!(doc.headings(), json!({ "headings": listed, "current": current }), "the caret in {block}");
    }
}

#[test]
fn a_numbered_heading_has_its_number() {
    let mut doc = written(&[("Heading 1", "Scope"), ("Heading 1", "Plan")]);
    run(&mut doc, "edit.selectAll", json!({}));
    run(&mut doc, "paragraph.numbering", json!({}));
    let headings = doc.headings();
    let numbers: Vec<&str> = headings["headings"].as_array().unwrap().iter().map(|heading| heading["number"].as_str().unwrap_or_default()).collect();
    assert_eq!(numbers, ["1.", "2."]);
}

#[test]
fn finding_text_does_not_open_the_navigation_pane() {
    let mut doc = written(&[("Heading 1", "Scope")]);
    run(&mut doc, "edit.find", json!({}));
    assert_eq!(doc.execute("view.state", json!({})).unwrap()["navPane"], false);
    run(&mut doc, "view.navigationPane", json!({}));
    assert_eq!(doc.execute("view.state", json!({})).unwrap()["navPane"], true);
}
