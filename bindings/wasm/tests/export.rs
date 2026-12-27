//! `file.export`: the File tab's Export buttons and the agent's `doc_export` take the file's bytes
//! from the engine as base64 and hand them to the host, which writes the new file (Kit UI protocol
//! `host/write` mode `export`, KHP A41). The engine writes nothing and the document stays as it was.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use base64::Engine as _;
use kition_doc_doc::StoryRef;
use kition_doc_kit::DocDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn document() -> DocDocument {
    let mut doc = DocDocument::create("Report.docx", 612, 792).unwrap();
    doc.execute("text.insert", json!({ "text": "Quarterly report" })).unwrap();
    doc
}

fn bytes(answer: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap()).unwrap()
}

#[test]
fn exports_the_document_as_pdf_bytes_without_changing_it() {
    let mut doc = document();
    let (revision, dirty, saved) = (doc.revision(), doc.dirty(), doc.save(None).unwrap());
    let answer = doc.execute("file.export", json!({ "format": "pdf" })).unwrap();
    let pdf = bytes(&answer);
    assert!(pdf.starts_with(b"%PDF-"), "{:?}", &pdf[..8.min(pdf.len())]);
    assert_eq!(answer["format"], "pdf");
    assert_eq!(answer["extension"], "pdf");
    assert_eq!(answer["mime"], "application/pdf");
    assert_eq!(answer["bytes"], pdf.len());
    assert!(answer.get("path").is_none(), "the host names and writes the file");
    assert_eq!((doc.revision(), doc.dirty()), (revision, dirty));
    assert_eq!(doc.save(None).unwrap(), saved);
}

#[test]
fn exports_one_page_as_a_png_at_a_scale() {
    let mut doc = document();
    let answer = doc.execute("file.export", json!({ "format": "png", "pages": "1", "scale": 1 })).unwrap();
    let png = bytes(&answer);
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!((answer["mime"].as_str(), answer["extension"].as_str()), (Some("image/png"), Some("png")));
    // A Letter page at 1 pixel per point.
    assert_eq!((answer["pixelWidth"].as_u64(), answer["pixelHeight"].as_u64()), (Some(612), Some(792)));
    let decoded = image::load_from_memory(&png).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (612, 792));
    let double = doc.execute("file.export", json!({ "format": "png" })).unwrap();
    assert_eq!(double["pixelWidth"].as_u64(), Some(1224), "2 pixels per point by default");
}

#[test]
fn refuses_a_format_or_page_it_cannot_write() {
    let mut doc = document();
    let error = doc.execute("file.export", json!({ "format": "odt" })).unwrap_err();
    assert!(error.contains("pdf") && error.contains("png") && error.contains("docx"), "{error}");
    let error = doc.execute("file.export", json!({ "format": "png", "pages": "9" })).unwrap_err();
    assert!(error.contains("no page 9"), "{error}");
    assert!(doc.execute("file.export", json!({})).is_err(), "a format is required");
    assert!(doc.execute("file.export", json!({ "format": "pdf", "path": "/tmp/x.pdf" })).is_err(), "no file system");
}

/// A `.kdoc` with two paragraphs and a table.
fn notes() -> DocDocument {
    let mut doc = DocDocument::create("Notes.kdoc", 612, 792).unwrap();
    doc.execute("text.insert", json!({ "text": "Harbour works" })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    doc.execute("text.insert", json!({ "text": "The quay wall" })).unwrap();
    doc.execute("text.newParagraph", json!({})).unwrap();
    doc.execute("table.insert", json!({ "cells": [["Stone", "1200"], ["Labour", "450"]] })).unwrap();
    doc
}

fn export_as_word(doc: &mut DocDocument) -> Value {
    doc.execute("file.export", json!({ "format": "docx" })).unwrap()
}

/// What `package`, a file `name`, holds.
fn read(name: &str, package: &[u8]) -> kition_doc_doc::Document {
    kition_doc_kit::kdm_model::decode(name, package).unwrap()
}

/// A `.kdoc` is exported as the Word document it is, and stays the `.kdoc` it was.
#[test]
fn a_kdoc_is_exported_as_a_word_document_that_opens_the_same() {
    let mut doc = notes();
    let (revision, dirty, saved) = (doc.revision(), doc.dirty(), doc.save(None).unwrap());
    let answer = export_as_word(&mut doc);
    let docx = bytes(&answer);
    assert_eq!((answer["format"].as_str(), answer["extension"].as_str()), (Some("docx"), Some("docx")));
    assert_eq!(answer["bytes"], docx.len());
    assert!(answer.get("note").is_none(), "nothing of it is left out: {answer}");
    let (was, is) = (read("Notes.kdoc", &saved), read("Notes.docx", &docx));
    assert!(was.plain_text(StoryRef::Body).contains("The quay wall"));
    assert_eq!(is.plain_text(StoryRef::Body), was.plain_text(StoryRef::Body));
    assert_eq!(is.para_paths(StoryRef::Body), was.para_paths(StoryRef::Body), "the table's cells too");
    DocDocument::open("Notes.docx", &docx).unwrap();
    assert_eq!((doc.revision(), doc.dirty()), (revision, dirty));
    assert!(doc.save(None).unwrap() == saved);
    // It is the whole document, and no picture of it.
    for params in [json!({ "format": "docx", "pages": "1" }), json!({ "format": "docx", "scale": 2 })] {
        let error = doc.execute("file.export", params).unwrap_err();
        assert!(error.contains("does not apply to docx"), "{error}");
    }
}

/// What a Word document does not hold of a `.kdoc` is said: how hard the pen was pressed, and which
/// account wrote a comment. The line and the comment are there.
#[test]
fn an_export_as_a_word_document_says_what_it_leaves_out() {
    let mut doc = notes();
    let ink = |points: Value| json!({ "strokes": [{ "points": points }], "placement": { "page": "page:1" } });
    doc.execute("drawing.ink", ink(json!([[100, 100, 0.4], [140, 120, 0.4], [180, 100, 0.4]]))).unwrap();
    assert!(export_as_word(&mut doc).get("note").is_none(), "pressed the same all along");
    doc.execute("drawing.ink", ink(json!([[100, 200, 0.2], [140, 220, 0.9], [180, 200, 0.4]]))).unwrap();
    let end = |off: u32| json!({ "story": "body", "path": [0], "off": off });
    doc.execute("select.range", json!({ "anchor": end(0), "focus": end(7) })).unwrap();
    doc.execute("comment.add", json!({ "body": "Which one?", "author": "person:ada", "name": "Ada" })).unwrap();
    let answer = export_as_word(&mut doc);
    assert_eq!(answer["note"], "The .docx does not hold the pressure of 1 pen stroke; the account of who wrote 1 comment: the name is there.");
    let is = read("Notes.docx", &bytes(&answer));
    let comments: Vec<(&str, String)> =
        is.comments.values().map(|comment| (comment.author.as_str(), is.plain_text(StoryRef::Part(comment.part)))).collect();
    assert_eq!(comments, [("Ada", "Which one?".to_owned())]);
}

/// kit.json declares what `file.export` writes, for the host's export check and the agent's
/// `doc_export` (`exports`, `agent.export`).
#[test]
fn the_manifest_declares_the_exports() {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let exports: Vec<(&str, &str, &str)> = manifest["exports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry["extension"].as_str().unwrap(), entry["mime"].as_str().unwrap(), entry["command"].as_str().unwrap()))
        .collect();
    let docx = ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "file.export");
    assert_eq!(exports, [("pdf", "application/pdf", "file.export"), ("png", "image/png", "file.export"), docx]);
    assert_eq!(manifest["agent"]["export"], json!({ "command": "file.export", "data": "data" }));
    let mut doc = document();
    for (extension, mime, command) in exports {
        let answer = doc.execute(command, json!({ "format": extension })).unwrap();
        assert_eq!((answer["extension"].as_str(), answer["mime"].as_str()), (Some(extension), Some(mime)));
        assert!(!bytes(&answer).is_empty());
    }
}
