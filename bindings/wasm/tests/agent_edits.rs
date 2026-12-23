//! What an agent's edit leaves alone: the text it writes stays as it wrote it, and what it did not
//! name stays as it was.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_doc_engine::Origin;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn agent(doc: &mut DocDocument, command: &str, params: Value) -> Value {
    doc.execute_as(command, params.clone(), &Origin::agent("agent:test")).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

/// The body's blocks as `doc_inspect` lists them.
fn blocks(doc: &DocDocument) -> Vec<Value> {
    doc.inspect().unwrap()["blocks"].as_array().unwrap().clone()
}

fn ids(doc: &DocDocument) -> Vec<String> {
    blocks(doc).iter().map(|block| block["id"].as_str().unwrap().to_owned()).collect()
}

fn texts(doc: &DocDocument) -> Vec<String> {
    blocks(doc).iter().map(|block| block["text"].as_str().unwrap_or_default().to_owned()).collect()
}

/// Everything the file keeps of the body block at `index`: its text, formats and properties.
fn whole(doc: &mut DocDocument, index: usize) -> Value {
    doc.execute("file.paragraph", json!({ "path": [index] })).unwrap()
}

/// A document whose paragraphs an agent wrote one after another.
fn written(paragraphs: &[&str]) -> DocDocument {
    let mut doc = DocDocument::create("Agent.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": paragraphs[0] })).unwrap();
    for text in &paragraphs[1..] {
        let last = ids(&doc).pop().unwrap();
        agent(&mut doc, "paragraph.insert", json!({ "after": last, "text": text }));
    }
    doc
}

fn caret(id: &str, off: usize) -> Value {
    json!({ "anchor": { "para": id, "off": off }, "focus": { "para": id, "off": off } })
}

/// AutoCorrect finishes the word a person typed before Enter. `paragraph.insert` is not typing:
/// the paragraph it goes after, and the text it is given, stay as they are.
#[test]
fn an_inserted_paragraph_leaves_the_last_word_before_it() {
    let words = ["npm", "see teh", "Copyright (c)", "wait...", "www.example.org", "the 1st"];
    let mut doc = written(&words);
    assert_eq!(texts(&doc), words);
    for (index, id) in ids(&doc).into_iter().enumerate().collect::<Vec<_>>().into_iter().rev() {
        let before = whole(&mut doc, index);
        agent(&mut doc, "paragraph.insert", json!({ "after": id, "text": "\"" }));
        assert_eq!(whole(&mut doc, index), before, "{} changed", words[index]);
        assert_eq!(texts(&doc)[index + 1], "\"", "the text given is written as it is");
    }
    doc.execute("paragraph.text", json!({ "index": 0, "text": "'" })).unwrap();
    assert_eq!(texts(&doc)[0], "'");
}

/// Nor is an agent's text at a caret: a space, a mark or a new paragraph after a word corrects
/// nothing. A person's does.
#[test]
fn an_agents_text_at_a_caret_is_written_as_it_is() {
    for mark in [" ", ".", "\"", "'"] {
        let mut doc = written(&["see teh"]);
        let id = ids(&doc)[0].clone();
        agent(&mut doc, "select.range", caret(&id, 7));
        agent(&mut doc, "text.insert", json!({ "text": mark }));
        assert_eq!(texts(&doc)[0], format!("see teh{mark}"));
    }
    let mut doc = written(&["wait..."]);
    let id = ids(&doc)[0].clone();
    agent(&mut doc, "select.range", caret(&id, 7));
    agent(&mut doc, "text.newParagraph", json!({}));
    assert_eq!(texts(&doc), ["wait...", ""]);

    let mut doc = DocDocument::create("Person.docx", 0, 0).unwrap();
    doc.execute("text.insert", json!({ "text": "see teh" })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    assert_eq!(texts(&doc)[0], "see the", "a person's Enter finishes the word");
}
