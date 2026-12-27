//! The seven comment commands as an agent runs them, in every kit alike (KitCommon CM-C2a), through
//! kition-sdk's shared contract (`kition_headless::comments_ready`) against the backend `kition-doc`
//! serves: a thread on a paragraph, moved to another, and `orphaned` once its paragraph is deleted;
//! in a Word document and in a `.kdoc`, which keep comments differently (case
//! `doc.review.comments/agent`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::Path;

use kition_doc_kit::DocDocument;
use kition_headless::comments_ready::{self, CommentPlace, CommentPlaces, Comments, Orphan, RunAsAgent, Selection};
use kition_kit::KitDocument;
use kition_kit::comments::CommentMembers;
use serde_json::{Value, json};

/// The paragraph of the sample that begins with `words`: where a thread on the whole of it is, as an
/// agent writes it and as the editor's panel sends it (the selection's anchor, with the place's name).
fn paragraph(blocks: &Value, words: &str) -> Result<CommentPlace, String> {
    let block = (blocks.as_array().into_iter().flatten())
        .find(|block| block["text"].as_str().is_some_and(|text| text.starts_with(words)))
        .ok_or_else(|| format!("no paragraph begins with {words:?}: {blocks}"))?;
    let listed = json!({
        "ids": [block["id"]],
        "field": "text",
        "range": { "start": 0, "end": block["text"].as_str().map_or(0, |text| text.chars().count()) },
        "page": "page:1",
        "quote": block["text"],
    });
    let mut editor = listed.clone();
    editor["label"] = json!("Page 1");
    Ok(CommentPlace { listed, editor: Some(editor), ..CommentPlace::new(json!({ "ids": [block["id"]] })) })
}

fn places(run: &mut RunAsAgent<'_>) -> Result<CommentPlaces, String> {
    let blocks = run("file.inspect", json!({ "text": true }))?["blocks"].clone();
    let anchor = paragraph(&blocks, "Sales rose")?;
    let end = json!({ "para": anchor.anchor["ids"][0], "off": anchor.listed["range"]["end"] });
    let whole = json!({ "anchor": { "para": anchor.anchor["ids"][0], "off": 0 }, "focus": end });
    Ok(CommentPlaces {
        elsewhere: paragraph(&blocks, "The team thanks")?,
        orphan: Orphan::After(vec![("select.range".to_owned(), whole), ("paragraph.delete".to_owned(), json!({}))]),
        anchor,
    })
}

/// Selects the text an anchor is on, as the person does.
fn select(doc: &mut DocDocument, anchor: &Value) -> Result<(), String> {
    let at = |end: &str| json!({ "para": anchor["ids"][0], "off": anchor["range"][end] });
    doc.execute("select.range", json!({ "anchor": at("start"), "focus": at("end") })).map(drop)
}

fn passes(file: &'static str) {
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let backend = || kition_doc::backend(&kition_doc::kit().unwrap());
    let comments =
        Comments { file, places, select: Selection::By(select), role: |doc: &mut DocDocument, role| doc.set_comment_role(role), undoes: true };
    if let Err(failures) = comments_ready::check(kition_doc::MANIFEST, repo, backend, comments) {
        panic!("{file}: {failures:#?}");
    }
}

#[test]
fn an_agents_comments_in_a_word_document_are_as_in_every_kit() {
    passes("basic.docx");
}

#[test]
fn an_agents_comments_in_a_kdoc_are_as_in_every_kit() {
    passes("basic.kdoc");
}
