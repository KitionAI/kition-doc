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

/// The text of the document's header or footer, a line for each paragraph (a page number is 1).
fn part(doc: &mut DocDocument, kind: &str) -> Vec<String> {
    let inspect = doc.execute("file.inspect", json!({})).unwrap();
    let parts: Vec<&Value> = inspect["parts"].as_array().unwrap().iter().filter(|part| part["kind"] == json!(kind)).collect();
    assert_eq!(parts.len(), 1, "one {kind}: {inspect}");
    parts[0]["text"].as_str().unwrap().lines().map(str::to_owned).collect()
}

/// A page number at the top or bottom of the page keeps what the header or footer says: it goes on
/// a line of its own, aligned as asked, and a second one takes the first one's place. An agent's
/// call and the editor's button run the same command.
#[test]
fn a_page_number_keeps_the_text_of_the_header_or_footer() {
    for (kind, insert, position) in [("footer", "footer.insert", "bottom"), ("header", "header.insert", "top")] {
        for by_agent in [true, false] {
            let run = |doc: &mut DocDocument, command: &str, params: Value| {
                if by_agent { agent(doc, command, params) } else { doc.execute(command, params).unwrap() }
            };
            let number = |align: &str| json!({ "position": position, "align": align });
            let mut doc = written(&["Body text"]);
            run(&mut doc, insert, json!({ "text": "Internal draft" }));
            let story = json!({ "part": run(&mut doc, "pageNumber.insert", number("right"))["story"] });
            assert_eq!(part(&mut doc, kind), ["Internal draft", "1"], "{kind}: the text stays, the number after it");
            let align = |doc: &mut DocDocument, line: usize| {
                doc.execute("file.paragraph", json!({ "path": [line], "story": story })).unwrap()["paragraph"]["props"]["align"].clone()
            };
            assert_eq!(align(&mut doc, 1), "right");
            assert_ne!(align(&mut doc, 0), "right", "the text keeps its alignment");
            // A number there already is replaced, not added to.
            run(&mut doc, "pageNumber.insert", number("center"));
            assert_eq!(part(&mut doc, kind), ["Internal draft", "1"], "{kind}: one number");
            assert_eq!(align(&mut doc, 1), "center");
            run(&mut doc, "pageNumber.insert", json!({ "position": position, "format": "x of y" }));
            assert_eq!(part(&mut doc, kind), ["Internal draft", "Page 1 of 1"]);
            run(&mut doc, "pageNumber.insert", number("center"));
            assert_eq!(part(&mut doc, kind), ["Internal draft", "1"], "the words of Page X of Y go with it");

            // In an empty header or footer the number is all there is, also the second time.
            let mut doc = written(&["Body text"]);
            run(&mut doc, "pageNumber.insert", number("center"));
            run(&mut doc, "pageNumber.insert", number("center"));
            assert_eq!(part(&mut doc, kind), ["1"], "{kind}: number after number");
        }
    }
}

/// A number written among other words is replaced where it is, and the words stay.
#[test]
fn a_page_number_among_words_is_replaced_in_place() {
    let mut doc = written(&["Body text"]);
    doc.execute("footer.insert", json!({ "text": "Draft, page " })).unwrap();
    doc.execute("caret.docEnd", json!({})).unwrap();
    doc.execute("pageNumber.insert", json!({ "position": "current" })).unwrap();
    doc.execute("text.insert", json!({ "text": " (confidential)" })).unwrap();
    assert_eq!(part(&mut doc, "footer"), ["Draft, page 1 (confidential)"]);
    doc.execute("header.close", json!({})).unwrap();
    agent(&mut doc, "pageNumber.insert", json!({ "position": "bottom", "align": "right" }));
    assert_eq!(part(&mut doc, "footer"), ["Draft, page 1 (confidential)"]);
}

/// The selection from `a` in the first paragraph to `b` in the paragraph at `last`.
fn range(doc: &DocDocument, a: usize, last: usize, b: usize) -> Value {
    let ids = ids(doc);
    json!({ "anchor": { "para": ids[0], "off": a }, "focus": { "para": ids[last], "off": b } })
}

/// A citation says where the selected text is from: it goes after the text and takes none of it,
/// within a paragraph and across two, for an agent's call and for the editor's button.
#[test]
fn a_citation_keeps_the_text_it_cites() {
    let source = json!({ "author": "Chen, Mei", "title": "Shared Spaces", "year": "2021" });
    for by_agent in [true, false] {
        for (last, off, expected) in
            [(0, 15, ["first: original(Chen, 2021) must stay.", "Second line."]), (1, 6, ["first: original must stay.", "Second(Chen, 2021) line."])]
        {
            let mut doc = written(&["first: original must stay.", "Second line."]);
            let selection = range(&doc, 7, last, off);
            for (command, params) in [("select.range", selection), ("citation.insert", json!({ "source": source }))] {
                if by_agent {
                    agent(&mut doc, command, params);
                } else {
                    doc.execute(command, params).unwrap();
                }
            }
            assert_eq!(texts(&doc), expected);
        }
    }
}
